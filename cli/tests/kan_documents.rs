//! `docs.store: kan-documents`: the Kan Project Documents client against a local mock (response
//! shapes from Kan's OpenAPI DTOs), the sync engine through it, and the store's config, sandbox,
//! guard and skills wording.

mod support;

use aiwf::docs_store::kan_documents::KanDocumentsClient;
use aiwf::docs_store::local::Collection;
use aiwf::docs_store::{DocsBackend, NewDoc, RemoteDoc, Revision, Stale, State, publish, pull};
use aiwf::schema::{DocsStoreKind, Tracker, WorkflowConfig};
use aiwf::tracker::kan::KanClient;
use aiwf::validate::validate_docs_repo;
use serde_json::{Value, json};
use std::path::Path;
use support::{MockServer, Route, route};

const BOARD: &str = "d0cs00000001";
const DOC: &str = "d0c000000001";
const CARD: &str = "c4rd00000003";
const PRD: &str = "prds/boost/prd.md";

const CONFIG: &str = "project: acme
workspace: /ws/acme
docs:
  store: kan-documents
  board: d0cs00000001
tracker: { kind: kan, site: https://kan.example.com, board: u53izm228xhr, defaultList: Backlog, clarificationList: Clarification }
repos: [{ name: acme-api, remote: r, baseBranch: main, language: go }]
layers: [{ id: api, name: API, repos: [acme-api], contract: c, surface: s }]
";

fn parse(yaml: &str) -> WorkflowConfig {
    serde_norway::from_str(yaml).unwrap()
}

fn client(server: &MockServer) -> KanDocumentsClient {
    client_with(server, CONFIG)
}

fn client_with(server: &MockServer, yaml: &str) -> KanDocumentsClient {
    KanDocumentsClient::new(&server.url, "kan_secret", parse(yaml).docs.kan_documents().unwrap().clone())
}

fn prd(status: &str) -> String {
    format!("---\narea: boost\ntitle: Boost\nstatus: {status}\nsources: [BET-1]\n---\n\n## Requirements\n\n### BR-1: Boost\n\nRiders earn more.\n")
}

/// The stored body of the PRD's document.
fn stored(text: &str) -> String {
    format!("{text}\n<!-- aiwf:path={PRD} -->\n")
}

/// `DocumentDto_Output` for `DOC` at `version`.
fn document(version: u64, body: &str) -> Value {
    json!({
        "publicId": DOC, "title": "PRD · Boost", "slug": "prd-boost", "version": version, "contentHash": format!("sha{version}"),
        "sizeBytes": body.len(), "createdAt": "2026-12-01T00:00:00.000Z", "updatedAt": null,
        "createdBy": { "name": "Eng" }, "updatedBy": { "name": "Rita" }, "body": body,
        "board": { "publicId": BOARD, "name": "Docs" }, "sections": [], "anchorAliases": [],
    })
}

/// `DocumentListResponseDto_Output`: the documents without their bodies.
fn listed(ids: &[&str]) -> Value {
    json!({ "results": ids.iter().map(|id| json!({ "publicId": id, "title": "t", "slug": "s", "version": 1 })).collect::<Vec<_>>() })
}

/// `DocumentRevisionListResponseDto_Output`, newest first: `(version, saver name)`, `None` for a
/// deleted account.
fn revisions(savers: &[(u64, Option<&str>)]) -> Value {
    let results: Vec<Value> = savers
        .iter()
        .map(|(version, name)| json!({ "version": version, "title": "t", "contentHash": "h", "createdBy": name.map(|name| json!({ "name": name })) }))
        .collect();
    json!({ "results": results, "nextBeforeVersion": null })
}

/// `GET /documents/{DOC}/revisions/{version}` with the PRD at `status`.
fn revision_route(version: u64, status: &str) -> Route {
    route("GET", &format!("/documents/{DOC}/revisions/{version}"), 200, json!({ "version": version, "body": stored(&prd(status)) }))
}

fn me() -> Route {
    route("GET", "/users/me", 200, json!({ "id": "u-agent", "email": "eng@example.com", "name": "Eng" }))
}

fn approved_doc(version: u64) -> RemoteDoc {
    RemoteDoc {
        id: DOC.into(),
        key: "prd-boost".into(),
        title: "PRD · Boost".into(),
        body: stored(&prd("approved")),
        approved: true,
        revision: Some(Revision { version, content_hash: format!("sha{version}") }),
    }
}

// ---------------------------------------------------------------- the client

#[test]
fn list_reads_every_document_in_full_with_its_slug_version_and_status() {
    let server = MockServer::start(vec![
        route("GET", &format!("/projects/{BOARD}/documents"), 200, listed(&[DOC])),
        route("GET", &format!("/documents/{DOC}"), 200, document(4, &stored(&prd("approved")))),
    ]);
    let docs = client(&server).list().unwrap();
    assert_eq!(docs, [approved_doc(4)]);
    assert_eq!(server.calls(), [format!("GET /projects/{BOARD}/documents"), format!("GET /documents/{DOC}")]);
    assert_eq!(server.requests()[0].authorization.as_deref(), Some("Bearer kan_secret"));
}

#[test]
fn create_sends_the_whole_body_with_a_slug_and_update_sends_its_base_version() {
    let server = MockServer::start(vec![
        route("POST", &format!("/projects/{BOARD}/documents"), 201, document(1, "x")),
        Route { body_contains: "\"baseVersion\":4,", ..route("PATCH", &format!("/documents/{DOC}"), 200, document(5, "x")) },
        route("PATCH", &format!("/documents/{DOC}"), 409, json!({ "statusCode": 409, "code": "conflict", "message": "saved since; now at version 4" })),
    ]);
    let kan = client(&server);

    // No create limit to work around: one request, the body whole.
    let body = "x".repeat(20_000);
    let new = NewDoc { path: PRD, collection: Collection::Prds, title: "PRD · Boost", body: &body, parent: None };
    let saved = kan.create(&new).unwrap();
    assert_eq!((saved.id.as_str(), saved.revision.map(|revision| revision.version)), (DOC, Some(1)));
    assert_eq!(server.requests()[0].json(), json!({ "title": "PRD · Boost", "slug": "prd-boost", "body": body }));

    let updated = kan.update(DOC, Some(4), "PRD · Boost", "new").unwrap();
    assert_eq!(updated, Some(Revision { version: 5, content_hash: "sha5".into() }));
    assert_eq!(server.requests()[1].json(), json!({ "baseVersion": 4, "title": "PRD · Boost", "body": "new" }));

    let stale = kan.update(DOC, Some(3), "PRD · Boost", "new").unwrap_err();
    assert!(stale.is::<Stale>(), "{stale:#}");
    assert!(kan.update(DOC, None, "t", "b").is_err(), "Kan needs a base version");
    assert_eq!(server.requests().len(), 3, "no request without a base version");
}

#[test]
fn an_approval_counts_only_when_someone_else_saved_every_approved_revision() {
    let check = |savers: &[(u64, Option<&str>)], current: u64, extra: Vec<Route>| {
        let mut routes = vec![me(), route("GET", &format!("/documents/{DOC}/revisions"), 200, revisions(savers))];
        routes.extend(extra);
        let server = MockServer::start(routes);
        let problem = client(&server).approval_problem(&approved_doc(current)).unwrap();
        (problem, server.calls())
    };

    // A reviewer flipped draft → approved in version 4.
    let (problem, calls) = check(&[(4, Some("Rita")), (3, Some("Eng"))], 4, vec![revision_route(3, "draft")]);
    assert_eq!(problem, None);
    assert_eq!(calls[0], format!("GET /documents/{DOC}/revisions?limit=100"));
    assert_eq!(calls[2], format!("GET /documents/{DOC}/revisions/3?include=body"));

    // aiwf's own account flipped it.
    let (problem, _) = check(&[(4, Some("Eng")), (3, Some("Eng"))], 4, vec![revision_route(3, "draft")]);
    assert!(problem.unwrap().starts_with("version 4 was saved with your own Kan account (Eng)"));

    // A reviewer approved in version 3; aiwf's account (named by its email) then saved version
    // 4, still approved, before Rita saved again: the approved text isn't only the reviewers'.
    let (problem, _) = check(
        &[(5, Some("Rita")), (4, Some("ENG@example.com")), (3, Some("Rita")), (2, Some("Eng"))],
        5,
        vec![revision_route(4, "approved"), revision_route(3, "approved"), revision_route(2, "draft")],
    );
    assert!(problem.unwrap().starts_with("version 4 was saved with your own Kan account"));

    // Kan can't say who saved it: never an approval.
    let (problem, _) = check(&[(4, None)], 4, vec![]);
    assert!(problem.unwrap().contains("deleted Kan account"));
    let (problem, _) = check(&[(4, Some(" "))], 4, vec![]);
    assert!(problem.unwrap().contains("no display name"));

    // A save made after the document was read doesn't concern its text.
    let (problem, _) = check(&[(6, Some("Eng")), (5, Some("Rita")), (4, Some("Eng"))], 5, vec![revision_route(4, "draft")]);
    assert_eq!(problem, None);

    // Self-approval allowed: nothing to check.
    let server = MockServer::start(vec![]);
    let allowed = client_with(&server, &CONFIG.replace("  board: d0cs00000001\n", "  board: d0cs00000001\n  allowSelfApproval: true\n"));
    assert_eq!(allowed.approval_problem(&approved_doc(4)).unwrap(), None);
    assert!(server.calls().is_empty());
}

#[test]
fn doctor_checks_the_token_the_board_and_project_documents_support() {
    let routes = |documents: Route| vec![me(), route("GET", &format!("/boards/{BOARD}"), 200, json!({ "publicId": BOARD, "name": "Docs" })), documents];
    let server = MockServer::start(routes(route("GET", &format!("/projects/{BOARD}/documents"), 200, listed(&[DOC, "d0c000000002"]))));
    let found = client(&server).doctor().unwrap();
    assert!(found.starts_with("project documents on board 'Docs' on 127.0.0.1 as Eng: 2 document(s)"), "{found}");

    let old = MockServer::start(routes(route("GET", &format!("/projects/{BOARD}/documents"), 404, json!({ "message": "Not found" }))));
    let error = client(&old).doctor().unwrap_err().to_string();
    assert!(error.contains("this Kan instance doesn't serve Project Documents") && error.contains("store: kan"), "{error}");

    // Through `aiwf doctor`'s remote store checks: the client, then whether the folder was pulled.
    let dir = tempfile::tempdir().unwrap();
    let checks = aiwf::doctor::remote_docs_checks(DocsStoreKind::KanDocuments, Ok(Box::new(client(&server))), dir.path());
    let messages: Vec<&str> = checks.iter().map(|check| check.message.as_str()).collect();
    assert!(messages[0].starts_with("Kan docs: project documents on board 'Docs'"), "{messages:?}");
    assert!(messages[1].starts_with("the docs folder has never been pulled from Kan"), "{messages:?}");
}

#[test]
fn a_published_spec_or_ticket_is_linked_to_its_tracker_card() {
    let tracker_board = json!({
        "publicId": "u53izm228xhr", "name": "Work", "workspace": { "cardPrefix": "BET" }, "labels": [],
        "lists": [{ "publicId": "list00backlog", "name": "Backlog", "cards": [{ "publicId": CARD, "cardNumber": 3 }] }],
    });
    let linked = |created: bool| json!({ "documentPublicId": DOC, "title": "t", "slug": "s", "anchor": null, "sectionMissing": false, "created": created });
    let server = MockServer::start(vec![
        route("GET", "/boards/u53izm228xhr", 200, tracker_board.clone()),
        route("POST", &format!("/cards/{CARD}/documents"), 200, linked(true)),
    ]);
    let Some(Tracker::Kan(tracker)) = parse(CONFIG).tracker else { unreachable!() };
    let kan = client(&server).with_cards(KanClient::new(&server.url, "kan_secret", tracker.clone()));

    let spec = |key: &str| format!("---\nkey: {key}\ntitle: Boost\nstatus: draft\n---\n");
    assert_eq!(kan.link(DOC, "specs/BET-3-boost/spec.md", &spec("BET-3")).as_deref(), Some("linked to card BET-3"));
    assert_eq!(server.requests()[1].json(), json!({ "documentPublicId": DOC }));
    let ticket = "---\ntitle: API\nissueKey: BET-3\n---\n";
    assert_eq!(kan.link(DOC, "specs/BET-3-boost/tickets/01-api.md", ticket).as_deref(), Some("linked to card BET-3"));

    // A draft key, an unpushed ticket or another kind of document: nothing to link, no request.
    let before = server.requests().len();
    assert_eq!(kan.link(DOC, "specs/DRAFT-1-boost/spec.md", &spec("DRAFT-1")), None);
    assert_eq!(kan.link(DOC, "specs/BET-3-boost/tickets/02-ui.md", "---\ntitle: UI\n---\n"), None);
    assert_eq!(kan.link(DOC, PRD, &prd("draft")), None);
    assert_eq!(server.requests().len(), before);

    // A card that isn't there is a note, never a failure.
    let missing = kan.link(DOC, "specs/BET-9-x/spec.md", &spec("BET-9")).unwrap();
    assert!(missing.starts_with("not linked to card BET-9: no card BET-9 on board 'Work'"), "{missing}");

    // Already linked: idempotent, nothing to report. Without a Kan tracker: no linking at all.
    let again = MockServer::start(vec![route("GET", "/boards/u53izm228xhr", 200, tracker_board), route("POST", &format!("/cards/{CARD}/documents"), 200, linked(false))]);
    let kan = client(&again).with_cards(KanClient::new(&again.url, "kan_secret", tracker));
    assert_eq!(kan.link(DOC, "specs/BET-3-boost/spec.md", &spec("BET-3")), None);
    assert_eq!(client(&again).link(DOC, "specs/BET-3-boost/spec.md", &spec("BET-3")), None);
}

// ---------------------------------------------------------------- the engine through the client

fn docs_folder() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("aiwf.yaml"), CONFIG).unwrap();
    dir
}

fn read(root: &Path, path: &str) -> String {
    std::fs::read_to_string(root.join(path)).unwrap()
}

fn errors(root: &Path) -> Vec<String> {
    validate_docs_repo(root).into_iter().filter(|issue| issue.level == aiwf::issues::Level::Error).map(|issue| issue.to_string()).collect()
}

fn labels(report: &aiwf::docs_store::Report) -> Vec<(&str, &str)> {
    report.lines.iter().map(|line| (line.label, line.path.as_str())).collect()
}

/// The board holding only the PRD's document, at `version` with `status`.
fn board_with_prd(version: u64, status: &str) -> Vec<Route> {
    vec![
        route("GET", &format!("/projects/{BOARD}/documents"), 200, listed(&[DOC])),
        route("GET", &format!("/documents/{DOC}"), 200, document(version, &stored(&prd(status)))),
    ]
}

#[test]
fn pull_records_the_reviewers_approval_and_version_and_publish_sends_it_back_as_draft() {
    let dir = docs_folder();
    let root = dir.path();
    let mut routes = board_with_prd(4, "approved");
    routes.extend([
        me(),
        route("GET", &format!("/documents/{DOC}/revisions"), 200, revisions(&[(4, Some("Rita")), (3, Some("Eng"))])),
        revision_route(3, "draft"),
        Route { body_contains: "\"baseVersion\":4,", ..route("PATCH", &format!("/documents/{DOC}"), 200, document(5, "x")) },
    ]);
    let server = MockServer::start(routes);
    let kan = client(&server);

    let report = pull(&kan, root, false).unwrap();
    assert_eq!(labels(&report), [("created", PRD)]);
    assert_eq!(report.lines[0].note, "approved");
    assert_eq!(read(root, PRD), prd("approved"));
    assert_eq!(read(root, &format!(".aiwf/approved/{PRD}")), prd("approved"));
    let entry = &State::load(root, "kan-documents").unwrap().docs[PRD];
    assert_eq!((entry.card.as_str(), entry.revision.clone()), (DOC, Some(Revision { version: 4, content_hash: "sha4".into() })));
    assert!(errors(root).is_empty(), "{:?}", errors(root));

    // The agent amends the approved PRD: validation reports it until it's approved again, and
    // publish sends it as a draft, based on the version pulled.
    std::fs::write(root.join(PRD), prd("approved").replace("Riders earn more.", "Riders earn double.")).unwrap();
    assert_eq!(errors(root).len(), 1);
    let report = publish(&kan, root, &parse(CONFIG), false).unwrap();
    assert_eq!(labels(&report), [("updated", PRD)], "{report:?}");
    let patch = server.requests().into_iter().find(|request| request.method == "PATCH").unwrap().json();
    assert_eq!(patch["baseVersion"], 4);
    assert_eq!(patch["body"], stored(&prd("draft").replace("Riders earn more.", "Riders earn double.")));
    assert_eq!(read(root, PRD), prd("draft").replace("Riders earn more.", "Riders earn double."));
    assert!(!root.join(format!(".aiwf/approved/{PRD}")).exists());
    assert_eq!(State::load(root, "kan-documents").unwrap().docs[PRD].revision.as_ref().map(|revision| revision.version), Some(5));
    assert!(errors(root).is_empty(), "back to a draft: {:?}", errors(root));
}

#[test]
fn publish_is_refused_over_a_save_made_since_the_last_pull_unless_forced() {
    let dir = docs_folder();
    let root = dir.path();
    pull(&client(&MockServer::start(board_with_prd(4, "draft"))), root, false).unwrap();
    std::fs::write(root.join(PRD), prd("draft").replace("Riders earn more.", "Edited locally.")).unwrap();

    // Since the pull, someone saved version 5 (same text, e.g. a rename): Kan refuses base 4.
    let mut routes = board_with_prd(5, "draft");
    routes.extend([
        Route { body_contains: "\"baseVersion\":5,", ..route("PATCH", &format!("/documents/{DOC}"), 200, document(6, "x")) },
        route("PATCH", &format!("/documents/{DOC}"), 409, json!({ "statusCode": 409, "code": "conflict", "message": "saved since" })),
    ]);
    let server = MockServer::start(routes);
    let report = publish(&client(&server), root, &parse(CONFIG), false).unwrap();
    assert_eq!(labels(&report), [("conflict", PRD)]);
    assert!(report.lines[0].note.starts_with("prd-boost changed in Kan since your last pull"), "{}", report.lines[0].note);

    // --force re-reads the current version and overwrites.
    let forced = publish(&client(&server), root, &parse(CONFIG), true).unwrap();
    assert_eq!(labels(&forced), [("updated", PRD)], "{forced:?}");
    let bases: Vec<Value> = server.requests().iter().filter(|request| request.method == "PATCH").map(|request| request.json()["baseVersion"].clone()).collect();
    assert_eq!(bases, [json!(4), json!(5)]);
}

#[test]
fn a_self_saved_approval_comes_down_as_a_draft_and_a_hand_approval_fails_validation() {
    let dir = docs_folder();
    let root = dir.path();
    let mut routes = board_with_prd(4, "approved");
    routes.extend([me(), route("GET", &format!("/documents/{DOC}/revisions"), 200, revisions(&[(4, Some("Eng"))]))]);
    let report = pull(&client(&MockServer::start(routes)), root, false).unwrap();
    assert!(report.lines[0].note.starts_with("approval ignored: version 4 was saved with your own Kan account (Eng)"), "{report:?}");
    assert_eq!(read(root, PRD), prd("draft"));
    assert!(!root.join(format!(".aiwf/approved/{PRD}")).exists());

    std::fs::write(root.join(PRD), prd("approved")).unwrap();
    let found = errors(root);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("is marked approved, but Kan hasn't approved this text") && found[0].contains("save its document in Kan with `status: approved`"), "{}", found[0]);
}

#[test]
fn architecture_documents_sync_with_no_approval_step() {
    let dir = docs_folder();
    let root = dir.path();
    let body = "# Architecture\n\nMoney flows through the ledger.\n\n<!-- aiwf:path=ARCHITECTURE.md -->\n";
    let server = MockServer::start(vec![
        route("GET", &format!("/projects/{BOARD}/documents"), 200, listed(&[DOC])),
        route("GET", &format!("/documents/{DOC}"), 200, document(2, body)),
    ]);
    let report = pull(&client(&server), root, false).unwrap();
    assert_eq!((labels(&report), report.lines[0].note.as_str()), (vec![("created", "ARCHITECTURE.md")], ""));
    assert_eq!(read(root, "ARCHITECTURE.md"), "# Architecture\n\nMoney flows through the ledger.\n");
    assert_eq!(server.calls().len(), 2, "no revision or user lookups");
    assert!(errors(root).is_empty(), "{:?}", errors(root));
}

// ---------------------------------------------------------------- config, sandbox, guard, skills

fn load(yaml: &str) -> Result<WorkflowConfig, String> {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("aiwf.yaml"), yaml).unwrap();
    aiwf::config::load_workflow_config(dir.path()).map_err(|issue| issue.to_string())
}

#[test]
fn the_store_inherits_the_kan_trackers_site_and_refuses_card_only_fields() {
    let config = load(CONFIG).unwrap();
    assert_eq!(config.docs.store(), DocsStoreKind::KanDocuments);
    assert_eq!(aiwf::docs_store::host(&config).as_deref(), Some("kan.example.com"));
    assert_eq!(config.docs.approved_label(), None);

    let no_tracker = CONFIG.replace("tracker: { kind: kan, site: https://kan.example.com, board: u53izm228xhr, defaultList: Backlog, clarificationList: Clarification }\n", "");
    assert!(load(&no_tracker).unwrap_err().contains("docs.site is required with `store: kan-documents` unless `tracker.kind` is `kan`"));
    let own_site = no_tracker.replace("  store: kan-documents\n", "  store: kan-documents\n  site: https://docs-kan.example.com\n");
    assert_eq!(aiwf::docs_store::host(&load(&own_site).unwrap()).as_deref(), Some("docs-kan.example.com"));

    for (field, error) in [
        ("  lists: { architecture: A, prds: P, specs: S }\n", "`lists` is only for `store: kan`"),
        ("  approvedLabel: Approved\n", "`approvedLabel` is only for `label-approved docs stores"),
        ("  draftLabel: Draft\n", "`draftLabel` is only for `label-approved docs stores"),
        ("  baseBranch: main\n", "`baseBranch` is only for `store: git`"),
    ] {
        let found = load(&CONFIG.replace("  board: d0cs00000001\n", &format!("  board: d0cs00000001\n{field}"))).unwrap_err();
        assert!(found.contains(error), "{field}: {found}");
    }
    assert!(load(&CONFIG.replace("  board: d0cs00000001\n", "")).unwrap_err().contains("missing field `board` (needed with `store: kan-documents`)"));
}

#[test]
fn the_sandbox_reaches_kan_runs_docs_commands_outside_and_the_guard_locks_the_records() {
    let config = parse(CONFIG);
    let (ws, docs) = (Path::new("/ws/acme"), Path::new("/docs"));
    let (settings, policy) = aiwf::settings::workspace_settings(&config, ws, docs, Path::new("/bin/aiwf")).unwrap();
    assert_eq!(settings["sandbox"]["network"]["allowedDomains"], json!(["kan.example.com"]));
    let excluded = settings["sandbox"]["excludedCommands"].to_string();
    assert!(excluded.contains("aiwf docs publish /ws/acme/.aiwf/guard.json") && excluded.contains("aiwf docs pull /ws/acme/.aiwf/guard.json"), "{excluded}");
    assert!(settings["sandbox"]["filesystem"]["denyWrite"].as_array().unwrap().contains(&json!("/docs/.aiwf")));

    // The policy names the store, and the guard reads it back.
    assert_eq!(serde_json::to_value(&policy).unwrap()["docsStore"], "kan-documents");
    let policy: aiwf::guard::GuardPolicy = serde_json::from_value(serde_json::to_value(&policy).unwrap()).unwrap();
    assert_eq!(policy.docs_store, DocsStoreKind::KanDocuments);
    let verdict = |command: &str| aiwf::guard::judge(command, ws, &policy);
    assert_eq!(verdict("aiwf docs pull /ws/acme/.aiwf/guard.json"), aiwf::guard::Verdict::Approve);
    assert_eq!(verdict("aiwf docs publish /ws/acme/.aiwf/guard.json"), aiwf::guard::Verdict::Defer);
    for path in ["/docs/.aiwf/kan-documents-docs-state.json", "/docs/.aiwf/approved/prds/boost/prd.md"] {
        assert!(aiwf::guard::check_write_path(path, ws, &policy).is_some_and(|reason| reason.contains("write-locked")), "{path}");
    }
}

#[test]
fn init_scaffolds_a_kan_documents_folder_that_validates() {
    let dir = tempfile::tempdir().unwrap();
    let docs = dir.path().join("docs");
    aiwf::init::init_docs_folder(&docs, DocsStoreKind::KanDocuments).unwrap();
    let yaml = read(&docs, "aiwf.yaml");
    assert!(yaml.contains("  store: kan-documents\n") && !yaml.contains("lists:") && !yaml.contains("approvedLabel"), "{yaml}");
    assert!(!docs.join(".github").exists());
    let issues: Vec<String> = validate_docs_repo(&docs).iter().map(ToString::to_string).collect();
    assert_eq!(issues, Vec::<String>::new());
}

#[test]
fn skills_and_workspace_doc_speak_of_revisions_and_status_approval_not_labels() {
    use aiwf::skills::{REFERENCE, SKILLS, SkillContext, TrackerTerms};
    let config = parse(CONFIG);
    let ws = Path::new("/ws/acme");
    let context = SkillContext {
        project: "acme",
        docs: Path::new("/docs/acme"),
        workspace: ws,
        base_branch: "",
        tracker: TrackerTerms::of(&config),
        sandboxed: true,
        docs_store: DocsStoreKind::KanDocuments,
    };
    let mut all = String::new();
    for (file, contents) in SKILLS.iter().flat_map(|skill| skill.files.iter()).chain(REFERENCE.iter()) {
        let rendered = context.render(contents);
        assert!(!rendered.contains("{{"), "{file}: unfilled placeholder");
        for wrong in ["approval label", "aiwf docs pr ", "docs PR", "with a comment saying what changed"] {
            assert!(!rendered.contains(wrong), "{file}: says {wrong:?}");
        }
        all.push_str(&rendered);
    }
    for wanted in [
        "## Kan project documents",
        "changes its `status: draft` to `status: approved`, and saves it",
        "as a new revision (Kan shows its line-by-line diff and who saved it)",
        "/docs/acme/.aiwf/kan-documents-docs-state.json",
        "aiwf docs publish /ws/acme/.aiwf/guard.json",
    ] {
        assert!(all.contains(wanted), "lacks {wanted:?}");
    }

    let state = aiwf::sync::WorkspaceState { project: "acme".into(), synced_at: "now".into(), repos: Default::default(), skipped: Default::default() };
    let doc = aiwf::workspace_doc::render_workspace_doc(&config, ws, Path::new("/docs"), &state);
    assert!(doc.contains("## Docs as Kan project documents") && doc.contains("each a document in Kan"), "{doc}");
    assert!(!doc.contains("{{"), "{doc}");
}

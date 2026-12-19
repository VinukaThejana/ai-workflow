//! The Kan docs store client against a local mock, with response shapes from Kan's OpenAPI DTOs.

mod support;

use aiwf::docs_store::kan::KanDocsClient;
use aiwf::docs_store::local::Collection;
use aiwf::docs_store::{DocsBackend, NewDoc, RemoteDoc};
use aiwf::schema::{DocsConfig, KanDocs, WorkflowConfig};
use serde_json::json;
use support::{MockServer, route};

const BOARD: &str = "d0cs00000001";
const CARD: &str = "c4rd00000001";

fn config(extra: &str) -> KanDocs {
    let yaml = format!(
        "project: acme\nworkspace: /ws\ndocs:\n  store: kan\n  board: {BOARD}\n  lists: {{ architecture: Architecture, prds: PRDs, specs: Specs }}\n  approvedLabel: Approved\n  draftLabel: Draft\n{extra}tracker: {{ kind: kan, site: https://kan.example.com, board: u53izm228xhr, defaultList: Backlog, clarificationList: Clarification }}\nrepos: [{{ name: a, remote: r, baseBranch: main, language: go }}]\nlayers: [{{ id: api, name: API, repos: [a], contract: c, surface: s }}]\n"
    );
    let config: WorkflowConfig = serde_norway::from_str(&yaml).unwrap();
    match config.docs {
        DocsConfig::Kan(kan) => kan,
        _ => unreachable!(),
    }
}

fn client(server: &MockServer) -> KanDocsClient {
    KanDocsClient::new(&server.url, "kan_secret", config(""))
}

/// `GET /boards/{id}`: the docs lists (Specs holds `CARD`), a work list, and both labels.
fn board() -> serde_json::Value {
    json!({
        "publicId": BOARD, "name": "Docs", "workspace": { "publicId": "ws0000000001", "cardPrefix": "BET" },
        "labels": [{ "publicId": "lbl00approve", "name": "Approved" }, { "publicId": "lbl0000draft", "name": "Draft" }],
        "lists": [
            { "publicId": "list00000arc", "name": "Architecture", "cards": [] },
            { "publicId": "list00000prd", "name": "PRDs", "cards": [] },
            { "publicId": "list0000spec", "name": "Specs", "cards": [{ "publicId": CARD, "cardNumber": 3 }] },
            { "publicId": "list0000work", "name": "Doing", "cards": [{ "publicId": "c4rd00000009", "cardNumber": 9 }] },
        ],
    })
}

fn me() -> serde_json::Value {
    json!({ "id": "u-agent", "email": "eng@example.com", "name": "Eng" })
}

#[test]
fn list_reads_only_cards_in_the_docs_lists_with_their_keys_and_approval() {
    let card = json!({ "publicId": CARD, "cardNumber": 3, "title": "Spec · BET-2 · Boost", "description": "body",
                       "labels": [{ "publicId": "lbl00approve", "name": "approved" }], "list": { "board": { "workspace": { "cardPrefix": "BET" } } } });
    let server = MockServer::start(vec![route("GET", &format!("/boards/{BOARD}"), 200, board()), route("GET", &format!("/cards/{CARD}"), 200, card)]);
    let docs = client(&server).list().unwrap();
    assert_eq!(docs.len(), 1, "the card in 'Doing' isn't read");
    assert_eq!((docs[0].key.as_str(), docs[0].body.as_str(), docs[0].approved), ("BET-3", "body", true));
}

#[test]
fn create_posts_a_placeholder_then_patches_a_description_over_kans_create_limit() {
    let server = MockServer::start(vec![
        route("GET", &format!("/boards/{BOARD}"), 200, board()),
        route("POST", "/cards", 201, json!({ "publicId": CARD })),
        route("PATCH", &format!("/cards/{CARD}"), 200, json!({ "publicId": CARD })),
    ]);
    let kan = client(&server);
    let doc = |body| NewDoc { path: "specs/BET-2-boost/spec.md", collection: Collection::Specs, title: "Spec · BET-2 · Boost", body, parent: None };

    assert_eq!(kan.create(&doc("short")).unwrap().id, CARD);
    let post = &server.requests()[1];
    assert_eq!(
        post.json(),
        json!({ "title": "Spec · BET-2 · Boost", "description": "short", "listPublicId": "list0000spec",
                "labelPublicIds": ["lbl0000draft"], "memberPublicIds": [], "position": "end" })
    );

    // POST /cards takes at most 10 000 characters; PATCH has no limit.
    let long = "x".repeat(12_000);
    kan.create(&doc(&long)).unwrap();
    let requests = server.requests();
    let (post, patch) = (&requests[2], &requests[3]);
    assert_eq!(post.json()["description"], "aiwf is uploading `specs/BET-2-boost/spec.md`…\n\n<!-- aiwf:path=specs/BET-2-boost/spec.md -->\n");
    assert_eq!((patch.method.as_str(), patch.json()), ("PATCH", json!({ "description": long })));
}

#[test]
fn a_ticket_goes_in_the_specs_list_under_its_spec_card() {
    let server = MockServer::start(vec![route("GET", &format!("/boards/{BOARD}"), 200, board()), route("POST", "/cards", 201, json!({ "publicId": "c4rd00000002" }))]);
    let ticket = NewDoc { path: "specs/BET-2-boost/tickets/01-api.md", collection: Collection::Tickets, title: "t", body: "b", parent: Some(CARD) };
    client(&server).create(&ticket).unwrap();
    let post = server.requests()[1].json();
    assert_eq!((post["listPublicId"].as_str(), post["parentCardPublicId"].as_str()), (Some("list0000spec"), Some(CARD)));
}

#[test]
fn marking_a_draft_withdraws_the_approval_label_and_adds_the_draft_label() {
    let server = MockServer::start(vec![
        route("GET", &format!("/boards/{BOARD}"), 200, board()),
        route("DELETE", &format!("/cards/{CARD}/labels/lbl00approve"), 200, json!({})),
        route("PUT", &format!("/cards/{CARD}/labels/lbl0000draft"), 200, json!({})),
    ]);
    let doc = RemoteDoc { id: CARD.into(), key: "BET-3".into(), title: "t".into(), body: "b".into(), approved: true, revision: None };
    client(&server).mark_draft(&doc).unwrap();
    assert_eq!(
        server.calls()[1..],
        [format!("DELETE /cards/{CARD}/labels/lbl00approve"), format!("PUT /cards/{CARD}/labels/lbl0000draft")]
    );
}

#[test]
fn an_approval_label_applied_with_aiwfs_own_account_is_a_problem() {
    let activities = |user: &str| {
        json!({ "results": [
            { "type": "card.updated.label.added", "user": { "id": user }, "label": { "publicId": "lbl00approve", "name": "Approved" } },
            { "type": "card.updated.label.added", "user": { "id": "u-agent" }, "label": { "publicId": "lbl0000draft", "name": "Draft" } },
        ] })
    };
    let doc = RemoteDoc { id: CARD.into(), key: "BET-3".into(), title: "t".into(), body: "b".into(), approved: true, revision: None };

    let server = MockServer::start(vec![route("GET", "/users/me", 200, me()), route("GET", &format!("/cards/{CARD}/activities"), 200, activities("u-agent"))]);
    let problem = client(&server).approval_problem(&doc).unwrap().unwrap();
    assert!(problem.starts_with("'Approved' was applied with your own Kan account (Eng)"), "{problem}");
    assert_eq!(server.calls()[1], format!("GET /cards/{CARD}/activities?limit=100&order=newest"));

    let reviewer = MockServer::start(vec![route("GET", "/users/me", 200, me()), route("GET", &format!("/cards/{CARD}/activities"), 200, activities("u-reviewer"))]);
    assert_eq!(client(&reviewer).approval_problem(&doc).unwrap(), None);

    let allowed = KanDocsClient::new(&server.url, "kan_secret", config("  allowSelfApproval: true\n"));
    assert_eq!(allowed.approval_problem(&doc).unwrap(), None);
}

#[test]
fn fetch_treats_a_deleted_or_archived_card_as_gone() {
    let server = MockServer::start(vec![
        route("GET", "/cards/c4rd00000404", 404, json!({ "message": "Card not found" })),
        route("GET", &format!("/cards/{CARD}"), 200, json!({ "publicId": CARD, "archivedAt": "2026-12-01T00:00:00.000Z" })),
    ]);
    assert!(client(&server).fetch("c4rd00000404").unwrap().is_none());
    assert!(client(&server).fetch(CARD).unwrap().is_none());
}

#[test]
fn doctor_names_every_missing_list_and_label() {
    let server = MockServer::start(vec![route("GET", "/users/me", 200, me()), route("GET", &format!("/boards/{BOARD}"), 200, board())]);
    assert_eq!(
        client(&server).doctor().unwrap(),
        "docs board 'Docs' on 127.0.0.1 as Eng: lists and labels found, approval is the 'Approved' label"
    );

    let mut bare = board();
    bare["lists"] = json!([{ "publicId": "list00000prd", "name": "PRDs", "cards": [] }]);
    bare["labels"] = json!([{ "publicId": "lbl0000draft", "name": "Draft" }]);
    let server = MockServer::start(vec![route("GET", "/users/me", 200, me()), route("GET", &format!("/boards/{BOARD}"), 200, bare)]);
    assert_eq!(
        client(&server).doctor().unwrap_err().to_string(),
        "docs board 'Docs' has no list 'Architecture' (docs.lists.architecture), list 'Specs' (docs.lists.specs), label 'Approved' (docs.approvedLabel). Create them on the board in Kan, or change aiwf.yaml's docs: block to names it has (lists: PRDs; labels: Draft)"
    );
}

#[test]
fn doctor_fails_without_a_token_and_warns_until_the_first_pull() {
    use aiwf::doctor::{Status, kan_docs_checks};
    let docs = tempfile::tempdir().unwrap();
    let statuses = |checks: Vec<aiwf::doctor::Check>| checks.into_iter().map(|check| (check.status, check.message)).collect::<Vec<_>>();

    let missing = statuses(kan_docs_checks(Err(anyhow::anyhow!("no Kan API key: set $AIWF_KAN_TOKEN")), docs.path()));
    assert_eq!(missing[0], (Status::Fail, "Kan docs: no Kan API key: set $AIWF_KAN_TOKEN. Needed to pull and publish the documents".to_owned()));
    assert_eq!(missing[1].0, Status::Warn);
    assert!(missing[1].1.starts_with("the docs folder has never been pulled from Kan"), "{}", missing[1].1);

    let server = MockServer::start(vec![route("GET", "/users/me", 200, me()), route("GET", &format!("/boards/{BOARD}"), 200, board())]);
    std::fs::create_dir_all(docs.path().join(".aiwf")).unwrap();
    std::fs::write(docs.path().join(".aiwf/kan-docs-state.json"), r#"{ "docs": { "ARCHITECTURE.md": { "card": "c4rd00000001", "remoteHash": "a", "localHash": "a" } } }"#).unwrap();
    let ready = statuses(kan_docs_checks(Ok(client(&server)), docs.path()));
    assert_eq!(ready.iter().map(|(status, _)| *status).collect::<Vec<_>>(), [Status::Ok, Status::Ok]);
    assert_eq!(ready[1].1, "Kan docs: 1 document(s) synced");
}

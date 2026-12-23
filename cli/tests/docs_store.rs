//! The remote docs store engine (`docs.store: kan`) against an in-memory backend: pull,
//! publish, conflicts, and approval enforced without git.

use aiwf::docs_store::local::Collection;
use aiwf::docs_store::{DocsBackend, NewDoc, RemoteDoc, Revision, Saved, State, publish, pull, status};
use aiwf::hashes::spec_hash;
use aiwf::validate::validate_docs_repo;
use anyhow::Result;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::Path;

/// One card in the fake board.
#[derive(Debug, Clone, Default)]
struct Card {
    title: String,
    body: String,
    approved: bool,
    draft: bool,
    parent: Option<String>,
    comments: Vec<String>,
    collection: Option<Collection>,
}

/// An in-memory docs store. Card ids are `card00000001`…, keys `BET-1`….
#[derive(Default)]
struct Fake {
    cards: RefCell<BTreeMap<String, Card>>,
    /// Cards whose approval was applied by the account aiwf runs as.
    self_approved: RefCell<Vec<String>>,
}

impl Fake {
    fn add(&self, body: &str, approved: bool) -> String {
        let mut cards = self.cards.borrow_mut();
        let id = format!("card{:08}", cards.len() + 1);
        cards.insert(id.clone(), Card { title: "t".into(), body: body.into(), approved, ..Card::default() });
        id
    }

    fn card(&self, id: &str) -> Card {
        self.cards.borrow()[id].clone()
    }

    fn edit(&self, id: &str, edit: impl FnOnce(&mut Card)) {
        edit(self.cards.borrow_mut().get_mut(id).unwrap());
    }

    fn doc(id: &str, card: &Card) -> RemoteDoc {
        let number = id.trim_start_matches("card").trim_start_matches('0');
        RemoteDoc { id: id.into(), key: format!("BET-{number}"), title: card.title.clone(), body: card.body.clone(), approved: card.approved, revision: None }
    }
}

impl DocsBackend for Fake {
    fn id(&self) -> &'static str {
        "kan"
    }
    fn name(&self) -> &'static str {
        "Kan"
    }
    fn approval_name(&self) -> &str {
        "Approved"
    }
    fn list(&self) -> Result<Vec<RemoteDoc>> {
        Ok(self.cards.borrow().iter().map(|(id, card)| Self::doc(id, card)).collect())
    }
    fn fetch(&self, id: &str) -> Result<Option<RemoteDoc>> {
        Ok(self.cards.borrow().get(id).map(|card| Self::doc(id, card)))
    }
    fn create(&self, doc: &NewDoc<'_>) -> Result<Saved> {
        let id = self.add(doc.body, false);
        self.edit(&id, |card| {
            card.title = doc.title.into();
            card.draft = true;
            card.parent = doc.parent.map(Into::into);
            card.collection = Some(doc.collection);
        });
        Ok(Saved { id, revision: None })
    }
    fn update(&self, id: &str, _base_version: Option<u64>, title: &str, body: &str) -> Result<Option<Revision>> {
        self.edit(id, |card| {
            card.title = title.into();
            card.body = body.into();
        });
        Ok(None)
    }
    fn mark_draft(&self, doc: &RemoteDoc) -> Result<()> {
        self.edit(&doc.id, |card| {
            card.approved = false;
            card.draft = true;
        });
        Ok(())
    }
    fn comment(&self, id: &str, markdown: &str) -> Result<()> {
        self.edit(id, |card| card.comments.push(markdown.into()));
        Ok(())
    }
    fn approval_problem(&self, doc: &RemoteDoc) -> Result<Option<String>> {
        Ok(self.self_approved.borrow().contains(&doc.id).then(|| "applied with your own Kan account".to_owned()))
    }
}

const CONFIG: &str = "project: acme
workspace: /ws/acme
docs:
  store: kan
  board: d0cs00000001
  lists: { architecture: Architecture, prds: PRDs, specs: Specs }
  approvedLabel: Approved
  draftLabel: Draft
tracker: { kind: kan, site: https://hasthiya-kan.vercel.app, board: u53izm228xhr, defaultList: Backlog, clarificationList: Clarification }
repos: [{ name: acme-api, remote: r, baseBranch: main, language: go }]
layers: [{ id: api, name: API, repos: [acme-api], contract: c, surface: s }]
";

fn prd(status: &str) -> String {
    format!("---\narea: boost\ntitle: Boost\nstatus: {status}\nsources: [BET-1]\n---\n\n## Requirements\n\n### BR-1: Boost\n\nRiders earn more.\n")
}

const SPEC_BODY: &str = "\n## Scenarios\n\n### S-1: Boost (BR-1)\n\n## Contracts\n\n### api\n\nGET /boost\n";

fn spec(status: &str) -> String {
    format!("---\nkey: BET-2\ntitle: Boost\nstatus: {status}\nsize: lite\nprdOverride: test\nrepos: {{ acme-api: {{ branch: main, commit: abcdef1 }} }}\n---\n{SPEC_BODY}")
}

fn ticket() -> String {
    format!(
        "---\ntitle: API\nlayer: api\nrepo: acme-api\ntype: task\nlabels: []\nbrs: [BR-1]\nscenarios: [S-1]\nspecHash: {}\n---\n\n### What this ticket implements\n\nGET /boost\n",
        spec_hash(SPEC_BODY)
    )
}

fn docs_folder() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("aiwf.yaml"), CONFIG).unwrap();
    dir
}

fn config(root: &Path) -> aiwf::schema::WorkflowConfig {
    aiwf::config::load_workflow_config(root).unwrap()
}

fn write(root: &Path, path: &str, text: &str) {
    std::fs::create_dir_all(root.join(path).parent().unwrap()).unwrap();
    std::fs::write(root.join(path), text).unwrap();
}

fn read(root: &Path, path: &str) -> String {
    std::fs::read_to_string(root.join(path)).unwrap()
}

fn labels(report: &aiwf::docs_store::Report) -> Vec<(String, String)> {
    report.lines.iter().map(|line| (line.label.to_owned(), line.path.clone())).collect()
}

fn errors(root: &Path) -> Vec<String> {
    validate_docs_repo(root).into_iter().filter(|issue| issue.level == aiwf::issues::Level::Error).map(|issue| issue.to_string()).collect()
}

#[test]
fn pull_writes_marked_cards_and_records_approval_from_the_label() {
    let dir = docs_folder();
    let root = dir.path();
    let fake = Fake::default();
    fake.add(&format!("{}\n<!-- aiwf:path=prds/boost/prd.md -->\n", prd("draft")), true);
    fake.add("A work card, not a document", false);
    fake.add("<!-- aiwf:path=../../etc/passwd.md -->", false);

    let report = pull(&fake, root, false).unwrap();
    assert_eq!(
        labels(&report),
        [("unmanaged".into(), "BET-2".into()), ("refused".into(), "BET-3".into()), ("created".into(), "prds/boost/prd.md".into())]
    );
    assert_eq!(report.problems(), 1);
    // The label approves: the pull writes `status: approved`, records that exact text, and keeps a copy.
    assert_eq!(read(root, "prds/boost/prd.md"), prd("approved"));
    assert_eq!(read(root, ".aiwf/approved/prds/boost/prd.md"), prd("approved"));
    assert!(errors(root).is_empty(), "{:?}", errors(root));

    // Pulling again changes nothing.
    let again = pull(&fake, root, false).unwrap();
    assert_eq!(labels(&again)[2], ("unchanged".into(), "prds/boost/prd.md".into()));
}

#[test]
fn editing_the_frontmatter_never_approves_and_editing_approved_text_withdraws_it() {
    let dir = docs_folder();
    let root = dir.path();
    let fake = Fake::default();
    let card = fake.add(&format!("{}\n<!-- aiwf:path=prds/boost/prd.md -->\n", prd("draft")), false);
    pull(&fake, root, false).unwrap();
    assert_eq!(read(root, "prds/boost/prd.md"), prd("draft"));

    // The agent marks it approved by hand: validation refuses, without any git.
    write(root, "prds/boost/prd.md", &prd("approved"));
    let found = errors(root);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].starts_with("prds/boost/prd.md: is marked approved, but Kan hasn't approved this text"), "{}", found[0]);

    // A reviewer approves the card; after a pull, the edited text still isn't approved.
    fake.edit(&card, |card| card.approved = true);
    let report = pull(&fake, root, false).unwrap();
    assert_eq!(labels(&report), [("kept".into(), "prds/boost/prd.md".into())]);
    write(root, "prds/boost/prd.md", &prd("approved").replace("Riders earn more.", "Riders earn double."));
    assert_eq!(errors(root).len(), 1);
}

#[test]
fn an_approval_applied_by_aiwfs_own_account_doesnt_count() {
    let dir = docs_folder();
    let root = dir.path();
    let fake = Fake::default();
    let card = fake.add(&format!("{}\n<!-- aiwf:path=prds/boost/prd.md -->\n", prd("draft")), true);
    fake.self_approved.borrow_mut().push(card);
    let report = pull(&fake, root, false).unwrap();
    assert!(report.lines[0].note.contains("approval ignored: applied with your own Kan account"), "{report:?}");
    assert_eq!(read(root, "prds/boost/prd.md"), prd("draft"));
    assert!(!root.join(".aiwf/approved/prds/boost/prd.md").exists());
}

#[test]
fn publish_creates_drafts_with_markers_and_tickets_under_their_approved_spec() {
    let dir = docs_folder();
    let root = dir.path();
    let fake = Fake::default();
    write(root, "prds/boost/prd.md", &prd("draft"));
    write(root, "specs/BET-2-boost/spec.md", &spec("approved"));

    let report = publish(&fake, root, &config(root), false).unwrap();
    assert_eq!(report.problems(), 0, "{report:?}");
    let card_of = |path: &str| State::load(root, "kan").unwrap().docs[path].card.clone();
    let spec_card = card_of("specs/BET-2-boost/spec.md");
    let card = fake.card(&spec_card);
    assert_eq!(card.title, "Spec · BET-2 · Boost");
    assert_eq!(card.collection, Some(Collection::Specs));
    assert!(card.body.ends_with("\n\n<!-- aiwf:path=specs/BET-2-boost/spec.md -->\n"), "{}", card.body);
    assert!(card.body.contains("status: draft") && card.draft && !card.approved, "a claimed approval goes up as a draft");
    assert_eq!(read(root, "specs/BET-2-boost/spec.md"), spec("draft"), "the local file follows");
    assert_eq!(card.comments.len(), 1);

    // A reviewer approves the spec in Kan; after a pull, its tickets publish under its card.
    fake.edit(&spec_card, |card| card.approved = true);
    pull(&fake, root, false).unwrap();
    write(root, "specs/BET-2-boost/tickets/01-api.md", &ticket());
    let report = publish(&fake, root, &config(root), false).unwrap();
    assert_eq!(
        labels(&report),
        [
            ("unchanged".into(), "prds/boost/prd.md".into()),
            ("unchanged".into(), "specs/BET-2-boost/spec.md".into()),
            ("created".into(), "specs/BET-2-boost/tickets/01-api.md".into()),
        ]
    );
    let ticket_card = fake.card(&card_of("specs/BET-2-boost/tickets/01-api.md"));
    assert_eq!(ticket_card.parent, Some(spec_card.clone()));
    assert_eq!(ticket_card.collection, Some(Collection::Tickets));
    assert!(fake.card(&spec_card).approved, "publishing tickets leaves the spec's approval alone");
}

#[test]
fn publishing_changed_approved_text_withdraws_its_approval_and_says_so() {
    let dir = docs_folder();
    let root = dir.path();
    let fake = Fake::default();
    let card = fake.add(&format!("{}\n<!-- aiwf:path=prds/boost/prd.md -->\n", prd("draft")), true);
    pull(&fake, root, false).unwrap();

    write(root, "prds/boost/prd.md", &prd("approved").replace("Riders earn more.", "Riders earn double."));
    let report = publish(&fake, root, &config(root), false).unwrap();
    assert_eq!(labels(&report), [("updated".into(), "prds/boost/prd.md".into())]);
    let card = fake.card(&card);
    assert!(!card.approved && card.draft);
    assert!(card.body.contains("Riders earn double.") && card.body.contains("status: draft"));
    assert!(card.comments[0].contains("+1 / −1 line(s)") && card.comments[0].contains("**Approved** was removed"), "{}", card.comments[0]);
    assert!(!root.join(".aiwf/approved/prds/boost/prd.md").exists());
    assert!(errors(root).is_empty(), "back to a draft: {:?}", errors(root));
}

#[test]
fn publish_refuses_cards_edited_in_kan_since_the_last_pull_unless_forced() {
    let dir = docs_folder();
    let root = dir.path();
    let fake = Fake::default();
    let card = fake.add(&format!("{}\n<!-- aiwf:path=prds/boost/prd.md -->\n", prd("draft")), false);
    pull(&fake, root, false).unwrap();
    fake.edit(&card, |card| card.body = card.body.replace("Riders earn more.", "Edited in Kan."));
    write(root, "prds/boost/prd.md", &prd("draft").replace("Riders earn more.", "Edited locally."));

    let report = publish(&fake, root, &config(root), false).unwrap();
    assert_eq!(labels(&report), [("conflict".into(), "prds/boost/prd.md".into())]);
    assert!(report.lines[0].note.contains("BET-1 changed in Kan since your last pull"), "{}", report.lines[0].note);
    assert!(fake.card(&card).body.contains("Edited in Kan."));

    let forced = publish(&fake, root, &config(root), true).unwrap();
    assert_eq!(forced.problems(), 0);
    assert!(fake.card(&card).body.contains("Edited locally."));
}

#[test]
fn pull_never_overwrites_local_edits_and_hands_over_a_conflict_to_merge() {
    let dir = docs_folder();
    let root = dir.path();
    let fake = Fake::default();
    let card = fake.add(&format!("{}\n<!-- aiwf:path=prds/boost/prd.md -->\n", prd("draft")), false);
    pull(&fake, root, false).unwrap();
    let local = prd("draft").replace("Riders earn more.", "Edited locally.");
    write(root, "prds/boost/prd.md", &local);
    fake.edit(&card, |card| card.body = card.body.replace("Riders earn more.", "Edited in Kan."));

    let preview = status(&fake, root).unwrap();
    assert_eq!(labels(&preview), [("conflict".into(), "prds/boost/prd.md".into())]);
    assert!(!root.join(".aiwf/remote/prds/boost/prd.md").exists(), "status writes nothing");

    let report = pull(&fake, root, false).unwrap();
    assert_eq!(labels(&report), [("conflict".into(), "prds/boost/prd.md".into())]);
    assert_eq!(read(root, "prds/boost/prd.md"), local);
    assert!(read(root, ".aiwf/remote/prds/boost/prd.md").contains("Edited in Kan."));

    // Having seen Kan's side, the merged file publishes without --force.
    write(root, "prds/boost/prd.md", &prd("draft").replace("Riders earn more.", "Edited locally. Edited in Kan."));
    let published = publish(&fake, root, &config(root), false).unwrap();
    assert_eq!(published.problems(), 0, "{published:?}");
    assert!(!root.join(".aiwf/remote/prds/boost/prd.md").exists());
}

#[test]
fn publish_validates_first_and_refuses_files_a_teammate_already_published() {
    let dir = docs_folder();
    let root = dir.path();
    let fake = Fake::default();
    write(root, "prds/boost/prd.md", &prd("draft").replace("area: boost", "area: wrong"));
    let error = publish(&fake, root, &config(root), false).unwrap_err().to_string();
    assert!(error.starts_with("aiwf validate found 1 error(s)"), "{error}");
    assert!(fake.cards.borrow().is_empty());

    write(root, "prds/boost/prd.md", &prd("draft"));
    fake.add(&format!("{}\n<!-- aiwf:path=prds/boost/prd.md -->\n", prd("draft")), false);
    let report = publish(&fake, root, &config(root), false).unwrap();
    assert_eq!(labels(&report), [("conflict".into(), "prds/boost/prd.md".into())]);
    assert!(report.lines[0].note.contains("BET-1 in Kan already holds this file"));
}

#[test]
fn cards_edited_into_html_or_claimed_twice_are_left_alone() {
    let dir = docs_folder();
    let root = dir.path();
    let fake = Fake::default();
    fake.add("<p>rich text</p>\n<!-- aiwf:path=architecture/money.md -->", false);
    fake.add("one\n<!-- aiwf:path=prds/boost/prd.md -->", false);
    fake.add("two\n<!-- aiwf:path=prds/boost/prd.md -->", false);
    let report = pull(&fake, root, false).unwrap();
    assert_eq!(labels(&report), [("skipped".into(), "architecture/money.md".into()), ("refused".into(), "prds/boost/prd.md".into())]);
    assert!(report.lines[1].note.starts_with("BET-2, BET-3 all say they hold this file"));
    assert!(!root.join("architecture/money.md").exists() && !root.join("prds/boost/prd.md").exists());
}

/// The git-free commands, through the real binary, in a docs folder that isn't a git repo.
#[test]
fn validate_hash_citations_and_drift_need_no_git() {
    let dir = docs_folder();
    let root = dir.path();
    write(root, "prds/boost/prd.md", &prd("draft"));
    write(root, "specs/BET-2-boost/spec.md", &spec("draft"));
    let run = |args: &[&str]| {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_aiwf"))
            .args(args)
            .current_dir(root)
            .env("AIWF_CONFIG", root.join("no-user-config.yaml"))
            .env("GIT_CEILING_DIRECTORIES", root.parent().unwrap())
            .output()
            .unwrap();
        let text = format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
        assert!(output.status.success(), "aiwf {args:?} failed:\n{text}");
        text
    };
    assert!(run(&["validate"]).contains("0 error(s)"));
    assert!(run(&["hash", "prd", "boost"]).starts_with("prd: { area: boost, brs: { BR-1: "));
    assert!(run(&["hash", "spec", "BET-2"]).starts_with("specHash: "));
    assert!(run(&["citations"]).contains("0 error(s)"));
    assert!(run(&["drift", "BET-2"]).contains("acme-api"));
}

/// `CONFIG` with its docs and tracker blocks swapped for `docs` and `tracker`.
fn config_with(docs: &str, tracker: &str) -> Result<aiwf::schema::WorkflowConfig, String> {
    let dir = tempfile::tempdir().unwrap();
    let base = CONFIG.split("docs:").next().unwrap();
    let rest = CONFIG.split_once("\nrepos:").unwrap().1;
    std::fs::write(dir.path().join("aiwf.yaml"), format!("{base}{docs}{tracker}repos:{rest}")).unwrap();
    aiwf::config::load_workflow_config(dir.path()).map_err(|issue| issue.to_string())
}

#[test]
fn the_docs_block_is_git_unless_it_says_kan_and_each_store_refuses_the_others_fields() {
    use aiwf::schema::DocsStoreKind;
    let git = config_with("docs: { baseBranch: develop }\n", "").unwrap();
    assert_eq!((git.docs.store(), git.docs.base_branch().map(ToString::to_string)), (DocsStoreKind::Git, Some("develop".into())));

    const KAN_DOCS: &str = "docs: { store: kan, board: d0cs00000001, lists: { architecture: A, prds: P, specs: S }, approvedLabel: Approved }\n";
    const KAN_TRACKER: &str = "tracker: { kind: kan, site: https://hasthiya-kan.vercel.app, board: u53izm228xhr, defaultList: B, clarificationList: C }\n";
    let kan = config_with(KAN_DOCS, KAN_TRACKER).unwrap();
    assert_eq!(kan.docs.store(), DocsStoreKind::Kan);
    assert_eq!(aiwf::docs_store::kan::host(&kan).as_deref(), Some("hasthiya-kan.vercel.app"), "the site comes from the Kan tracker");

    for (docs, tracker, error) in [
        (KAN_DOCS, "", "docs.site is required with `store: kan` unless `tracker.kind` is `kan`"),
        ("docs: { baseBranch: main, board: d0cs00000001 }\n", "", "`board` is only for `store: kan or kan-documents`"),
        (&KAN_DOCS.replace("store: kan,", "store: kan, baseBranch: main,"), KAN_TRACKER, "baseBranch"),
        (&KAN_DOCS.replace(", approvedLabel: Approved", ""), KAN_TRACKER, "approvedLabel"),
        ("docs: { store: notion }\n", "", "unknown variant `notion`"),
    ] {
        let found = config_with(docs, tracker).unwrap_err();
        assert!(found.contains(error), "{docs}: {found}");
    }
}

#[test]
fn the_sandbox_reaches_the_docs_host_runs_kan_docs_commands_outside_and_locks_the_records() {
    let dir = docs_folder();
    let docs = dir.path();
    // No tracker: the docs site is the only host the shell reaches.
    let yaml = CONFIG
        .replace("  store: kan\n", "  store: kan\n  site: https://docs-kan.example.com\n")
        .replace("tracker: { kind: kan, site: https://hasthiya-kan.vercel.app, board: u53izm228xhr, defaultList: Backlog, clarificationList: Clarification }\n", "");
    let config: aiwf::schema::WorkflowConfig = serde_norway::from_str(&yaml).unwrap();
    let ws = Path::new("/ws/acme");
    let (settings, policy) = aiwf::settings::workspace_settings(&config, ws, docs, Path::new("/bin/aiwf")).unwrap();
    assert_eq!(settings["sandbox"]["network"]["allowedDomains"], serde_json::json!(["docs-kan.example.com"]));
    let excluded: Vec<&str> = settings["sandbox"]["excludedCommands"].as_array().unwrap().iter().filter_map(|command| command.as_str()).collect();
    for sub in ["sync", "fetch", "pull", "push", "publish"] {
        assert!(excluded.contains(&format!("aiwf docs {sub} /ws/acme/.aiwf/guard.json").as_str()), "{sub}: {excluded:?}");
    }
    // Publishing rewrites the team's records, so it asks in every mode; reading them doesn't.
    let ask = settings["permissions"]["ask"].to_string();
    assert!(ask.contains("Bash(aiwf docs publish /ws/acme/.aiwf/guard.json)") && !ask.contains("aiwf docs pull"), "{ask}");
    let locked = docs.join(".aiwf").display().to_string();
    assert!(settings["sandbox"]["filesystem"]["denyWrite"].as_array().unwrap().iter().any(|path| path.as_str() == Some(&locked)));
    assert_eq!((policy.docs_store, policy.docs_base_branch.as_str()), (aiwf::schema::DocsStoreKind::Kan, ""));
}

#[test]
fn init_with_the_kan_store_writes_no_git_scaffolding() {
    let dir = tempfile::tempdir().unwrap();
    let docs = dir.path().join("acme/docs");
    aiwf::init::init_docs_folder(&docs, aiwf::schema::DocsStoreKind::Kan).unwrap();
    assert!(docs.join("aiwf.yaml").is_file() && docs.join("ARCHITECTURE.md").is_file());
    for path in [".github", "prds/.gitkeep", "specs/.gitkeep"] {
        assert!(!docs.join(path).exists(), "{path} written");
    }
    let yaml = read(&docs, "aiwf.yaml");
    assert!(yaml.contains("  store: kan\n") && !yaml.contains("baseBranch: main\n  #"), "{yaml}");
    let issues: Vec<String> = validate_docs_repo(&docs).iter().map(ToString::to_string).collect();
    assert_eq!(issues, Vec::<String>::new());
}

#[test]
fn the_workspace_doc_sends_kan_projects_to_pull_and_publish() {
    let dir = docs_folder();
    let state = aiwf::sync::WorkspaceState { project: "acme".into(), synced_at: "now".into(), repos: Default::default(), skipped: Default::default() };
    let doc = aiwf::workspace_doc::render_workspace_doc(&config(dir.path()), Path::new("/ws/acme"), Path::new("/docs"), &state);
    assert!(doc.contains("## Docs on the Kan board") && doc.contains("aiwf docs publish /ws/acme/.aiwf/guard.json"), "{doc}");
    assert!(!doc.contains("{{") && !doc.contains("## Docs repo git and PRs") && !doc.contains("docs PR"), "{doc}");
}

#[test]
fn every_docs_store_and_tracker_combination_parses_inherits_hosts_and_inits_cleanly() {
    use aiwf::schema::DocsStoreKind;

    // 1. All 8 `aiwf init --docs-store <store>` scaffolds pass validation with 0 errors.
    for store in [
        DocsStoreKind::Git,
        DocsStoreKind::Local,
        DocsStoreKind::Kan,
        DocsStoreKind::KanDocuments,
        DocsStoreKind::Jira,
        DocsStoreKind::Confluence,
        DocsStoreKind::Linear,
        DocsStoreKind::GitHub,
    ] {
        let dir = tempfile::tempdir().unwrap();
        let docs = dir.path().join("docs");
        aiwf::init::init_docs_folder(&docs, store).unwrap();
        assert_eq!(docs.join(".github").exists(), store == DocsStoreKind::Git, "store={store:?}");
        let issues: Vec<String> = validate_docs_repo(&docs).iter().map(ToString::to_string).collect();
        assert_eq!(issues, Vec::<String>::new(), "store={store:?}");
    }

    // 2. Kan docs + Jira tracker: sandbox allows BOTH hosts!
    let kan_jira = config_with(
        "docs: { store: kan, site: https://kan.acme.com, board: d0cs00000001, lists: { architecture: A, prds: P, specs: S }, approvedLabel: Approved }\n",
        "tracker: { kind: jira, site: acme.atlassian.net, project: AC, intakeProjects: [AC], issueTypes: { epic: Epic, task: Task, bug: Bug }, links: { blocks: Blocks, defect: Defect }, clarificationStatus: CLARIFICATION }\n",
    )
    .unwrap();
    let (settings, _) = aiwf::settings::workspace_settings(&kan_jira, Path::new("/ws/acme"), Path::new("/docs/acme"), Path::new("/bin/aiwf")).unwrap();
    let domains = settings["sandbox"]["network"]["allowedDomains"].as_array().unwrap();
    assert_eq!(domains, &vec![serde_json::json!("acme.atlassian.net"), serde_json::json!("kan.acme.com")]);

    // 3. Jira docs + Jira tracker: inherits site & project cleanly.
    let both_jira = config_with(
        "docs: { store: jira, approvedLabel: aiwf-approved }\n",
        "tracker: { kind: jira, site: acme.atlassian.net, project: AC, intakeProjects: [AC], issueTypes: { epic: Epic, task: Task, bug: Bug }, links: { blocks: Blocks, defect: Defect }, clarificationStatus: CLARIFICATION }\n",
    )
    .unwrap();
    assert_eq!(both_jira.docs.store(), DocsStoreKind::Jira);
    assert_eq!(aiwf::docs_store::host(&both_jira).as_deref(), Some("acme.atlassian.net"));
    assert_eq!(aiwf::docs_store::jira::project(&both_jira).map(|p| &**p), Some("AC"));

    // 4. Confluence docs + Jira tracker: inherits Atlassian site.
    let conf_jira = config_with(
        "docs: { store: confluence, space: DOCS, approvedLabel: aiwf-approved }\n",
        "tracker: { kind: jira, site: acme.atlassian.net, project: AC, intakeProjects: [AC], issueTypes: { epic: Epic, task: Task, bug: Bug }, links: { blocks: Blocks, defect: Defect }, clarificationStatus: CLARIFICATION }\n",
    )
    .unwrap();
    assert_eq!(conf_jira.docs.store(), DocsStoreKind::Confluence);
    assert_eq!(aiwf::docs_store::host(&conf_jira).as_deref(), Some("acme.atlassian.net"));

    // 5. Linear docs + Linear tracker: inherits team.
    let both_linear = config_with(
        "docs: { store: linear, approvedLabel: aiwf-approved }\n",
        "tracker: { kind: linear, team: ENG, clarificationState: Clarification }\n",
    )
    .unwrap();
    assert_eq!(both_linear.docs.store(), DocsStoreKind::Linear);
    assert_eq!(aiwf::docs_store::host(&both_linear).as_deref(), Some("api.linear.app"));
    assert_eq!(aiwf::docs_store::linear::team(&both_linear).map(|t| &**t), Some("ENG"));

    // 6. GitHub Issues docs + GitHub Issues tracker: inherits repo.
    let both_gh = config_with(
        "docs: { store: github, approvedLabel: aiwf-approved }\n",
        "tracker: { kind: github, repo: acme/app, clarificationLabel: clarification }\n",
    )
    .unwrap();
    assert_eq!(both_gh.docs.store(), DocsStoreKind::GitHub);
    assert_eq!(aiwf::docs_store::host(&both_gh).as_deref(), Some("api.github.com"));
    assert_eq!(aiwf::docs_store::github::repo(&both_gh).map(|r| &**r), Some("acme/app"));

    // 7. All local: local docs + no tracker.
    let all_local = config_with("docs: { store: local }\n", "tracker: { kind: none }\n").unwrap();
    assert_eq!(all_local.docs.store(), DocsStoreKind::Local);
    assert_eq!(aiwf::docs_store::host(&all_local), None);
    let (local_settings, local_policy) = aiwf::settings::workspace_settings(&all_local, Path::new("/ws/acme"), Path::new("/docs/acme"), Path::new("/bin/aiwf")).unwrap();
    assert_eq!(local_settings["sandbox"]["network"]["allowedDomains"], serde_json::json!([]));
    assert_eq!(local_policy.docs_store, DocsStoreKind::Local);
}

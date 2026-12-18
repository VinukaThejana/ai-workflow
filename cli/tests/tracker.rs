//! The tracker layer across backends: `tracker:` parsing and the legacy `jira:`, key styles per
//! project, sandbox hosts, doctor and the workspace doc.

use aiwf::config::load_workflow_config;
use aiwf::schema::WorkflowConfig;
use aiwf::tracker::{self, KeyStyle};
use aiwf::validate::validate_docs_repo;
use std::path::Path;

const BASE: &str = r#"project: acme
workspace: /ws/acme
docs: { baseBranch: main }
repos: [{ name: acme-api, remote: r, baseBranch: main, language: go }]
layers: [{ id: api, name: API, repos: [acme-api], contract: c, surface: s, labels: [backend] }]
"#;
const JIRA: &str = "jira: { site: acme.atlassian.net, project: AC, intakeProjects: [AC], issueTypes: { epic: E, task: T, bug: B }, links: { blocks: B, defect: D }, clarificationStatus: CLARIFICATION }\n";
const KAN: &str = "tracker: { kind: kan, site: https://hasthiya-kan.vercel.app/, board: u53izm228xhr, defaultList: Backlog, clarificationList: Clarification }\n";
const LINEAR: &str = "tracker: { kind: linear, team: ENG, clarificationState: Needs info }\n";
const GITHUB: &str = "tracker: { kind: github, repo: acme/issues, clarificationLabel: needs-info }\n";

/// A docs repo with `BASE` plus `extra` as its aiwf.yaml.
fn docs_repo(extra: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("aiwf.yaml"), format!("{BASE}{extra}")).unwrap();
    dir
}

fn load(extra: &str) -> Result<WorkflowConfig, String> {
    load_workflow_config(docs_repo(extra).path()).map_err(|issue| issue.to_string())
}

#[test]
fn each_kind_selects_its_backend_and_no_block_means_no_tracker() {
    for (extra, name, keys) in [
        (KAN, "Kan", KeyStyle::KanCard),
        (LINEAR, "Linear", KeyStyle::Prefixed),
        (GITHUB, "GitHub Issues", KeyStyle::GitHub),
        (JIRA, "Jira", KeyStyle::Prefixed),
        (&JIRA.replacen("jira: {", "tracker: { kind: jira,", 1), "Jira", KeyStyle::Prefixed),
    ] {
        let config = load(extra).unwrap();
        let active = tracker::active(&config).unwrap_or_else(|| panic!("{extra}: no tracker"));
        assert_eq!((active.name(), active.keys()), (name, keys), "{extra}");
    }
    for extra in ["", "tracker: { kind: none }\n", &KAN.replacen("kind: kan,", "kind: kan, enabled: false,", 1)] {
        assert!(tracker::active(&load(extra).unwrap()).is_none(), "{extra}");
    }
}

#[test]
fn tracker_and_an_enabled_legacy_jira_block_cant_both_be_on() {
    let error = load(&format!("{KAN}{JIRA}")).unwrap_err();
    assert!(error.starts_with("aiwf.yaml: both `tracker:` and the legacy `jira:` are enabled"), "{error}");
    // A legacy block that's switched off can stay beside `tracker:`.
    let config = load(&format!("{KAN}{}", JIRA.replacen("jira: {", "jira: { enabled: false,", 1))).unwrap();
    assert_eq!(tracker::active(&config).unwrap().name(), "Kan");
}

#[test]
fn backend_fields_are_checked_like_every_other_field() {
    for (extra, expected) in [
        ("tracker: { kind: trello }\n", "unknown variant `trello`"),
        (&KAN.replace("board: u53izm228xhr", "board: U53"), "must be a Kan public id"),
        (&KAN.replace("defaultList: Backlog,", "defaultList: Backlog, colour: red,"), "unknown field `colour`"),
        (&KAN.replace("https://hasthiya-kan.vercel.app/", "http://kan.local/api"), "must be a host like"),
        (&GITHUB.replace("acme/issues", "acme"), "must be a GitHub repo like 'org/name'"),
        (&LINEAR.replace("team: ENG", "team: eng"), "must be a Linear team key like 'ENG'"),
    ] {
        let error = load(extra).unwrap_err();
        assert!(error.contains(expected), "{extra}: {error}");
    }
}

#[test]
fn layer_labels_take_the_old_jira_labels_name_but_not_both() {
    let old = BASE.replace("labels: [backend]", "jiraLabels: [backend]");
    let config: WorkflowConfig = serde_norway::from_str(&old).unwrap();
    assert_eq!(&*config.layers[0].labels[0], "backend");
    let both = BASE.replace("labels: [backend]", "labels: [backend], jiraLabels: [api]");
    assert!(serde_norway::from_str::<WorkflowConfig>(&both).unwrap_err().to_string().contains("duplicate field"));
}

#[test]
fn key_styles_accept_their_own_keys_and_drafts_only_in_documents() {
    let cases = [
        (KeyStyle::Prefixed, ["AC-12", "ENG-7"], ["u53izm228xhr", "ac-12"]),
        (KeyStyle::KanCard, ["u53izm228xhr", "BET-12"], ["u53izm228xh", "BET-"]),
        (KeyStyle::GitHub, ["GH-1", "GH-123"], ["AC-12", "GH-0"]),
    ];
    for (style, good, bad) in cases {
        for key in good {
            assert!(style.is_issue_key(key) && style.is_document_key(key), "{style:?} should accept {key}");
        }
        for key in bad {
            assert!(!style.is_document_key(key), "{style:?} should refuse {key}");
        }
        assert!(style.is_document_key("DRAFT-3"), "{style:?}: drafts name documents");
    }
    assert!(!KeyStyle::KanCard.is_issue_key("DRAFT-3") && !KeyStyle::GitHub.is_issue_key("DRAFT-3"));
    // Kan commands take a card key in any case; Kan resolves it on the board.
    assert!(KeyStyle::KanCard.is_issue_key("bet-12") && !KeyStyle::KanCard.is_issue_key("draft-3"));
}

/// Writes a PRD citing `sources` and a minimal spec under `specs/<key>-boost/`.
fn write_docs(root: &Path, sources: &str, key: &str) {
    let prd = format!("---\narea: boost\ntitle: Boost\nstatus: draft\nsources: [{sources}]\n---\n\n## Requirements\n\n### BR-1: Boost\n");
    std::fs::create_dir_all(root.join("prds/boost")).unwrap();
    std::fs::write(root.join("prds/boost/prd.md"), prd).unwrap();
    let spec = format!("---\nkey: {key}\ntitle: Boost\nstatus: draft\nprdOverride: test\nrepos: {{}}\n---\n\n## Scenarios\n\n### S-1: Boost (BR-1)\n");
    let folder = root.join(format!("specs/{key}-boost"));
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("spec.md"), spec).unwrap();
}

fn key_errors(extra: &str, sources: &str, key: &str) -> Vec<String> {
    let repo = docs_repo(extra);
    write_docs(repo.path(), sources, key);
    validate_docs_repo(repo.path())
        .iter()
        .map(ToString::to_string)
        .filter(|issue| issue.contains("this project uses"))
        .collect()
}

#[test]
fn validation_holds_each_project_to_its_trackers_key_style() {
    assert_eq!(key_errors(KAN, "u53izm228xhr, DRAFT-2", "c4rd00000001"), Vec::<String>::new());
    assert_eq!(key_errors(KAN, "BET-4", "BET-5"), Vec::<String>::new(), "Kan's <cardPrefix>-<cardNumber> keys");
    assert_eq!(key_errors(GITHUB, "GH-4", "DRAFT-1"), Vec::<String>::new());
    assert_eq!(key_errors(JIRA, "AC-4", "AC-5"), Vec::<String>::new());
    assert_eq!(key_errors("", "AC-4", "DRAFT-1"), Vec::<String>::new());

    assert_eq!(
        key_errors(JIRA, "u53izm228xhr", "AC-5"),
        ["prds/boost/prd.md: sources: 'u53izm228xhr' isn't a key like 'PROJ-123' or 'DRAFT-n' (this project uses Jira)"]
    );
    assert_eq!(
        key_errors(GITHUB, "AC-4", "c4rd00000001"),
        [
            "prds/boost/prd.md: sources: 'AC-4' isn't a GitHub issue key like 'GH-123' or 'DRAFT-n' (this project uses GitHub Issues)",
            "specs/c4rd00000001-boost/spec.md: key: 'c4rd00000001' isn't a GitHub issue key like 'GH-123' or 'DRAFT-n' (this project uses GitHub Issues)",
        ]
    );
    // A switched-off tracker still decides, since the documents were written against it.
    let github_off = GITHUB.replacen("kind: github,", "kind: github, enabled: false,", 1);
    assert_eq!(key_errors(&github_off, "AC-4", "GH-5").len(), 1);
}

#[test]
fn a_tickets_issue_key_takes_the_old_jira_key_name_and_must_be_real() {
    let repo = docs_repo(KAN);
    write_docs(repo.path(), "DRAFT-1", "DRAFT-1");
    let ticket = |key_field: &str| {
        format!("---\ntitle: t\nlayer: api\nrepo: acme-api\ntype: task\nlabels: []\nbrs: [BR-1]\nscenarios: [S-1]\nspecHash: 000000000000\n{key_field}\n---\n")
    };
    let tickets = repo.path().join("specs/DRAFT-1-boost/tickets");
    std::fs::create_dir_all(&tickets).unwrap();
    std::fs::write(tickets.join("01-api.md"), ticket("jiraKey: c4rd00000001")).unwrap();
    std::fs::write(tickets.join("02-api.md"), ticket("issueKey: DRAFT-4")).unwrap();
    let issues: Vec<String> = validate_docs_repo(repo.path()).iter().map(ToString::to_string).filter(|issue| issue.contains("issueKey")).collect();
    assert_eq!(issues, ["specs/DRAFT-1-boost/tickets/02-api.md: issueKey: 'DRAFT-4' isn't a Kan card key like 'BET-12' or card id like 'u53izm228xhr' (this project uses Kan)"]);
}

#[test]
fn the_sandbox_lets_the_shell_reach_only_the_active_trackers_host() {
    for (extra, hosts) in [
        (KAN, vec!["hasthiya-kan.vercel.app"]),
        (LINEAR, vec!["api.linear.app"]),
        (GITHUB, vec!["api.github.com"]),
        (JIRA, vec!["acme.atlassian.net"]),
        ("", vec![]),
        (&GITHUB.replacen("kind: github,", "kind: github, enabled: false,", 1), vec![]),
    ] {
        let root = tempfile::tempdir().unwrap();
        let (workspace, docs) = (root.path().join("ws"), root.path().join("docs"));
        std::fs::create_dir_all(&docs).unwrap();
        let config: WorkflowConfig = serde_norway::from_str(&format!("{BASE}{extra}")).unwrap();
        let (settings, _) = aiwf::settings::workspace_settings(&config, &workspace, &docs, Path::new("/bin/aiwf")).unwrap();
        assert_eq!(settings["sandbox"]["network"]["allowedDomains"], serde_json::json!(hosts), "{extra}");
    }
}

#[test]
fn doctor_reports_no_tracker_as_fine_and_missing_credentials_as_a_warning() {
    use aiwf::doctor::{Status, check_tracker};
    let user = aiwf::schema::UserConfig::default();
    let off = check_tracker(&load("").unwrap(), &user);
    assert_eq!(off.status, Status::Ok);
    assert!(off.message.starts_with("no issue tracker is on"), "{}", off.message);

    // Jira without `jira.email` warns before reading any token.
    let jira = check_tracker(&load(JIRA).unwrap(), &user);
    assert_eq!(jira.status, Status::Warn);
    assert!(jira.message.starts_with("Jira: no Jira email"), "{}", jira.message);
}

#[test]
fn issue_commands_refuse_keys_of_another_trackers_style() {
    let config = load(KAN).unwrap();
    let kan = tracker::active(&config).unwrap();
    assert!(tracker::check_issue_key(kan, "u53izm228xhr").is_ok());
    let error = tracker::check_issue_key(kan, "../users/me").unwrap_err().to_string();
    assert_eq!(error, "'../users/me' isn't a Kan key: expected a Kan card key like 'BET-12' or card id like 'u53izm228xhr'");
    assert!(tracker::check_issue_key(kan, "BET-12").is_ok() && tracker::check_issue_key(kan, "bet-12").is_ok());
    let none = tracker::connect(&load("").unwrap(), &aiwf::schema::UserConfig::default());
    assert!(none.err().unwrap().to_string().starts_with("no issue tracker is on for project 'acme'"));
}

#[test]
fn the_workspace_doc_names_the_tracker_or_the_offline_mode() {
    let state = aiwf::sync::WorkspaceState { project: "acme".into(), synced_at: "now".into(), repos: Default::default(), skipped: Default::default() };
    let render = |extra: &str| aiwf::workspace_doc::render_workspace_doc(&load(extra).unwrap(), Path::new("/ws/acme"), Path::new("/docs"), &state);
    assert!(render(KAN).contains("## Issue tracker\n\nKan (keys look like `BET-12`). Read and update it only through `aiwf issue`"));
    assert!(render("").contains("## Issue tracker\n\nNone is connected"));
    assert!(render(KAN).contains("| Ticket title |"));
}

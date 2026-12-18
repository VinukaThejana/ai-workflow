use aiwf::config::load_workflow_config;
use aiwf::docs::GhOutput;
use aiwf::repo::{
    AddRepoRequest, CreateRepoRequest, Visibility, add_repo, create_repo_with, derive_repo_name, edit_aiwf_yaml,
    normalize_remote, parse_github_slug,
};
use aiwf::schema::{Slug, UserConfig};
use aiwf::sync::Change;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::process::Command;

fn git(cwd: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(args)
        .current_dir(cwd)
        .env("GIT_AUTHOR_NAME", "test")
        .env("GIT_AUTHOR_EMAIL", "test@example.com")
        .env("GIT_COMMITTER_NAME", "test")
        .env("GIT_COMMITTER_EMAIL", "test@example.com")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(output.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

/// Creates a local bare remote with one commit on `branch`.
fn make_remote(root: &Path, folder_name: &str, branch: &str) -> String {
    let url = root.join(format!("{folder_name}.git")).display().to_string();
    let seed = root.join(format!("{folder_name}-seed"));
    git(root, &["init", "--quiet", "--bare", &format!("--initial-branch={branch}"), &url]);
    git(root, &["clone", "--quiet", &url, &seed.display().to_string()]);
    std::fs::write(seed.join("README.md"), format!("{folder_name}\n")).unwrap();
    git(&seed, &["add", "README.md"]);
    git(&seed, &["commit", "--quiet", "-m", "init"]);
    git(&seed, &["push", "--quiet", "origin", &format!("HEAD:{branch}")]);
    url
}

fn starter_docs(root: &Path, initial_remote: &str) -> PathBuf {
    let docs = root.join("docs");
    std::fs::create_dir_all(&docs).unwrap();
    let yaml = format!(
        r#"# Project config comment that must survive edits.
project: acme
workspace: {ws}
docs:
  baseBranch: main

# Repos list comment.
repos:
  - name: acme-api
    remote: "{initial_remote}"
    baseBranch: main
    language: typescript
    role: backend

# Layers list comment.
layers:
  - id: api
    name: API
    repos: [acme-api]
    contract: types
    surface: "[Backend]"
  - id: worker
    name: Worker
    repos:
      - acme-api
    contract: events
    surface: "[Worker]"

jira:
  enabled: false
  site: acme.atlassian.net
  project: AC
  intakeProjects: [AC]
  issueTypes: {{ epic: Epic, task: Task, bug: Bug }}
  links: {{ blocks: Blocks, defect: Defect }}
  clarificationStatus: CLARIFICATION

sandbox:
  enabled: true

deny:
  - "**/.env*"
"#,
        ws = root.join("ws").display()
    );
    std::fs::write(docs.join("aiwf.yaml"), yaml).unwrap();
    docs
}

#[test]
fn normalizes_shorthand_and_derives_names() {
    assert_eq!(&*normalize_remote("Edine-Services/ting-payments").unwrap(), "git@github.com:Edine-Services/ting-payments.git");
    assert_eq!(&*normalize_remote("git@github.com:org/svc.git").unwrap(), "git@github.com:org/svc.git");
    assert_eq!(&*normalize_remote("https://github.com/org/svc.git").unwrap(), "https://github.com/org/svc.git");
    assert!(normalize_remote("--upload-pack=sh").is_err());

    assert_eq!(&*derive_repo_name("git@github.com:org/ting-payments.git").unwrap(), "ting-payments");
    assert_eq!(&*derive_repo_name("https://github.com/org/ting_mobile/").unwrap(), "ting_mobile");
    assert_eq!(&*derive_repo_name("/tmp/local-svc.git").unwrap(), "local-svc");
}

#[test]
fn adds_repo_detects_default_branch_preserves_comments_updates_layers_and_syncs() {
    let root = tempfile::tempdir().unwrap();
    let api_remote = make_remote(root.path(), "acme-api", "main");
    let payments_remote = make_remote(root.path(), "acme-payments", "development");
    let docs = starter_docs(root.path(), &api_remote);

    let outcome = add_repo(
        &docs,
        &UserConfig::default(),
        &AddRepoRequest {
            remote: payments_remote.clone(),
            name: None,
            branch: None, // auto-detected as `development`
            language: Some("go".into()),
            role: Some("backend".into()),
            layers: vec!["api".into(), "worker".into()],
            no_sync: false,
        },
        &|_, _| None,
    )
    .unwrap();

    assert_eq!(outcome.name, "acme-payments");
    assert_eq!(outcome.base_branch, "development");
    assert_eq!(outcome.layers, vec!["api", "worker"]);
    assert!(outcome.sync_results.iter().any(|r| r.repo == "acme-payments" && r.change() == Some(Change::Cloned)));

    // Comments and security fields remain intact while config parses cleanly.
    let raw = std::fs::read_to_string(docs.join("aiwf.yaml")).unwrap();
    assert!(raw.contains("# Project config comment that must survive edits."), "{raw}");
    assert!(raw.contains("# Layers list comment."), "{raw}");

    let config = load_workflow_config(&docs).unwrap();
    assert_eq!(config.repos.len(), 2);
    assert_eq!(&*config.repos[1].name, "acme-payments");
    assert_eq!(&*config.repos[1].base_branch, "development");
    assert_eq!(&*config.repos[1].language, "go");
    assert_eq!(config.repos[1].role.as_deref(), Some("backend"));
    assert!(config.sandbox.enabled);
    assert_eq!(config.deny.len(), 1);
    assert!(config.layers[0].repos.iter().any(|r| &**r == "acme-payments"));
    assert!(config.layers[1].repos.iter().any(|r| &**r == "acme-payments"));

    // New clone is now in the workspace and listed in generated CLAUDE.md + settings.json.
    let ws = outcome.workspace.unwrap();
    assert!(ws.join("acme-payments/README.md").is_file());
    let claude_md = std::fs::read_to_string(ws.join("CLAUDE.md")).unwrap();
    assert!(claude_md.contains("`acme-payments`"), "{claude_md}");
}

#[test]
fn rejects_duplicates_unknown_layers_and_unreachable_remotes_without_touching_config() {
    let root = tempfile::tempdir().unwrap();
    let api_remote = make_remote(root.path(), "acme-api", "main");
    let extra_remote = make_remote(root.path(), "acme-billing", "main");
    let docs = starter_docs(root.path(), &api_remote);
    let before = std::fs::read_to_string(docs.join("aiwf.yaml")).unwrap();

    // Duplicate name.
    let dup = add_repo(
        &docs,
        &UserConfig::default(),
        &AddRepoRequest {
            remote: extra_remote.clone(),
            name: Some("acme-api".into()),
            branch: None,
            language: None,
            role: None,
            layers: Vec::new(),
            no_sync: true,
        },
        &|_, _| None,
    )
    .unwrap_err()
    .to_string();
    assert!(dup.contains("already in aiwf.yaml"), "{dup}");

    // Unknown layer.
    let bad_layer = add_repo(
        &docs,
        &UserConfig::default(),
        &AddRepoRequest {
            remote: extra_remote.clone(),
            name: None,
            branch: None,
            language: None,
            role: None,
            layers: vec!["nonexistent".into()],
            no_sync: true,
        },
        &|_, _| None,
    )
    .unwrap_err()
    .to_string();
    assert!(bad_layer.contains("unknown layer 'nonexistent'"), "{bad_layer}");

    // Wrong explicit branch.
    let bad_branch = add_repo(
        &docs,
        &UserConfig::default(),
        &AddRepoRequest {
            remote: extra_remote,
            name: None,
            branch: Some("does-not-exist".into()),
            language: None,
            role: None,
            layers: Vec::new(),
            no_sync: true,
        },
        &|_, _| None,
    )
    .unwrap_err()
    .to_string();
    assert!(bad_branch.contains("branch 'does-not-exist' was not found"), "{bad_branch}");

    assert_eq!(std::fs::read_to_string(docs.join("aiwf.yaml")).unwrap(), before);
}

#[test]
fn edit_aiwf_yaml_handles_flow_style_layers_too() {
    let flow = r#"project: acme
workspace: /tmp/ws
docs: { baseBranch: main }
repos:
  - { name: acme-api, remote: "git@github.com:acme/api.git", baseBranch: main, language: typescript }
layers:
  - { id: api, name: API, repos: [acme-api], contract: types, surface: "[Backend]" }
jira:
  enabled: false
  site: acme.atlassian.net
  project: AC
  intakeProjects: [AC]
  issueTypes: { epic: Epic, task: Task, bug: Bug }
  links: { blocks: Blocks, defect: Defect }
  clarificationStatus: CLARIFICATION
"#;
    let edited = edit_aiwf_yaml(
        flow,
        "acme-billing",
        "git@github.com:acme/billing.git",
        "main",
        "go",
        Some("backend"),
        &[Slug::try_from("api".to_owned()).unwrap()],
    )
    .unwrap();
    let parsed: aiwf::schema::WorkflowConfig = serde_norway::from_str(&edited).unwrap();
    assert_eq!(parsed.repos.len(), 2);
    assert_eq!(parsed.layers[0].repos.len(), 2);
    assert_eq!(&*parsed.layers[0].repos[1], "acme-billing");
}

fn gh_ok(out: &str) -> GhOutput {
    GhOutput { ok: true, not_found: false, out: out.to_owned(), err: String::new() }
}

#[test]
fn validates_github_slugs_strictly() {
    assert_eq!(parse_github_slug("Edine-Services/ting-payments").unwrap(), ("Edine-Services".into(), "ting-payments".into()));
    for bad in ["noslash", "a/b/c", "-evil/repo", "org/-evil", "org/repo.git", "org/..", "org/a b"] {
        assert!(parse_github_slug(bad).is_err(), "should reject {bad:?}");
    }
}

#[test]
fn create_repo_creates_private_github_repo_creates_custom_branch_updates_config_and_syncs() {
    let root = tempfile::tempdir().unwrap();
    let api_remote = make_remote(root.path(), "acme-api", "main");
    let docs = starter_docs(root.path(), &api_remote);

    // Rewrite `git@github.com:acme/` to `root.path()` so `create_repo_with` probes and clones the
    // local bare repo that our fake `gh` initializes on `gh repo create`!
    let user: UserConfig = serde_norway::from_str(&format!(
        "remoteRewrites:\n  - {{ from: \"git@github.com:acme/\", to: \"{}/\" }}\n",
        root.path().display()
    ))
    .unwrap();

    let calls = RefCell::new(Vec::<Vec<String>>::new());
    let outcome = create_repo_with(
        &docs,
        &user,
        &CreateRepoRequest {
            slug: "acme/acme-payments".into(),
            visibility: Visibility::Private,
            description: Some("Payments service".into()),
            name: None,
            branch: Some("development".into()),
            language: Some("rust".into()),
            role: Some("backend".into()),
            layers: vec!["api".into()],
            no_sync: false,
        },
        &|args, _, _| {
            calls.borrow_mut().push(args.iter().map(|s| (*s).to_owned()).collect());
            match args {
                ["auth", "status"] => gh_ok("logged in"),
                ["repo", "create", "acme/acme-payments", "--private", "--add-readme", "--description=Payments service"] => {
                    // Simulate GitHub creating the repo with an initial commit on `main`.
                    make_remote(root.path(), "acme-payments", "main");
                    gh_ok("https://github.com/acme/acme-payments")
                }
                ["api", "repos/acme/acme-payments/git/refs", "-f", ref_field, "-f", sha_field] => {
                    assert_eq!(*ref_field, "ref=refs/heads/development");
                    let sha = sha_field.strip_prefix("sha=").unwrap();
                    let bare = root.path().join("acme-payments.git");
                    git(&bare, &["update-ref", "refs/heads/development", sha]);
                    gh_ok("{}")
                }
                other => panic!("unexpected gh call: {other:?}"),
            }
        },
        &|_, _| None,
    )
    .unwrap();

    assert_eq!(outcome.name, "acme-payments");
    assert_eq!(outcome.remote, "git@github.com:acme/acme-payments.git");
    assert_eq!(outcome.base_branch, "development");
    assert!(outcome.sync_results.iter().any(|r| r.repo == "acme-payments" && r.change() == Some(Change::Cloned)));
    assert_eq!(calls.borrow().len(), 3);

    let config = load_workflow_config(&docs).unwrap();
    assert_eq!(config.repos.len(), 2);
    assert_eq!(&*config.repos[1].remote, "git@github.com:acme/acme-payments.git");
    assert_eq!(&*config.repos[1].base_branch, "development");
    assert!(config.layers[0].repos.iter().any(|r| &**r == "acme-payments"));
    assert!(outcome.workspace.unwrap().join("acme-payments/README.md").is_file());
}

#[test]
fn create_repo_validates_before_calling_gh() {
    let root = tempfile::tempdir().unwrap();
    let api_remote = make_remote(root.path(), "acme-api", "main");
    let docs = starter_docs(root.path(), &api_remote);
    let before = std::fs::read_to_string(docs.join("aiwf.yaml")).unwrap();

    let err = create_repo_with(
        &docs,
        &UserConfig::default(),
        &CreateRepoRequest {
            slug: "acme/acme-api".into(), // duplicate name
            visibility: Visibility::Private,
            description: None,
            name: None,
            branch: None,
            language: None,
            role: None,
            layers: Vec::new(),
            no_sync: true,
        },
        &|args, _, _| panic!("gh must not be called when preconditions fail: {args:?}"),
        &|_, _| None,
    )
    .unwrap_err()
    .to_string();
    assert!(err.contains("already in aiwf.yaml"), "{err}");
    assert_eq!(std::fs::read_to_string(docs.join("aiwf.yaml")).unwrap(), before);
}

#[test]
fn edit_aiwf_yaml_leaves_a_kan_docs_block_as_it_was() {
    let kan = "project: acme
workspace: /tmp/ws
docs:
  store: kan
  board: d0cs00000001
  lists:
    architecture: Architecture
    prds: PRDs
    specs: Specs
  approvedLabel: Approved
tracker: { kind: kan, site: https://hasthiya-kan.vercel.app, board: u53izm228xhr, defaultList: Backlog, clarificationList: Clarification }
repos:
  - { name: acme-api, remote: \"git@github.com:acme/api.git\", baseBranch: main, language: go }
layers:
  - { id: api, name: API, repos: [acme-api], contract: types, surface: s }
";
    let edited = edit_aiwf_yaml(kan, "acme-billing", "git@github.com:acme/billing.git", "main", "go", None, &[]).unwrap();
    let (before, after): (aiwf::schema::WorkflowConfig, aiwf::schema::WorkflowConfig) =
        (serde_norway::from_str(kan).unwrap(), serde_norway::from_str(&edited).unwrap());
    assert_eq!(after.docs, before.docs);
    assert_eq!(after.repos.len(), 2);
    assert!(edited.starts_with(kan.split("repos:").next().unwrap()), "{edited}");
}

use aiwf::config::load_workflow_config;
use aiwf::doctor::{Status, run_doctor};
use aiwf::drift::{Drift, find_spec, spec_drift};
use aiwf::schema::{UserConfig, WorkflowConfig};
use aiwf::settings::{
    ANTIGRAVITY_HOOKS_FILE, GEMINI_SETTINGS_FILE, docs_excluded_commands, docs_push_command, repo_add_command,
    repo_create_command, workspace_settings,
};
use aiwf::sync::{Change, IndexMode, STATE_FILE, WorkspaceState, sync_workspace};
use aiwf::workspace_doc::{WORKSPACE_DOC, WORKSPACE_DOCS};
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

/// A local bare repo standing in for GitHub, plus a seed checkout to push new commits from.
struct Remote {
    url: String,
    seed: PathBuf,
}

impl Remote {
    fn new(root: &Path) -> Self {
        let url = root.join("remote.git").display().to_string();
        let seed = root.join("seed");
        git(root, &["init", "--quiet", "--bare", "--initial-branch=main", &url]);
        git(root, &["clone", "--quiet", &url, &seed.display().to_string()]);
        let remote = Self { url, seed };
        remote.commit("README.md");
        remote
    }

    fn commit(&self, file: &str) -> String {
        self.commit_to("main", file)
    }

    /// Commits `file` on top of the seed's HEAD and pushes it to `branch` on the remote.
    fn commit_to(&self, branch: &str, file: &str) -> String {
        std::fs::write(self.seed.join(file), file).unwrap();
        git(&self.seed, &["add", file]);
        git(&self.seed, &["commit", "--quiet", "-m", file]);
        git(&self.seed, &["push", "--quiet", "origin", &format!("HEAD:{branch}")]);
        git(&self.seed, &["rev-parse", "HEAD"])
    }
}

/// Writes a docs repo whose aiwf.yaml points one repo at `remote`, and loads it.
fn docs_repo(root: &Path, remote: &str) -> (PathBuf, WorkflowConfig) {
    let docs = root.join("docs");
    std::fs::create_dir_all(&docs).unwrap();
    let yaml = format!(
        r#"project: acme
workspace: {ws}
docs: {{ baseBranch: main }}
repos:
  - {{ name: acme-api, remote: "{remote}", baseBranch: main, language: typescript }}
layers:
  - {{ id: api, name: API, repos: [acme-api], contract: types, surface: "[Backend]" }}
jira:
  site: acme.atlassian.net
  project: AC
  intakeProjects: [AC]
  issueTypes: {{ epic: Epic, task: Task, bug: Bug }}
  links: {{ blocks: Blocks, defect: Defect }}
  clarificationStatus: CLARIFICATION
deny: ["**/.env*"]
"#,
        ws = root.join("ws").display()
    );
    std::fs::write(docs.join("aiwf.yaml"), yaml).unwrap();
    let config = load_workflow_config(&docs).unwrap();
    (docs, config)
}

#[test]
fn clones_then_fast_forwards_and_reindexes_only_what_changed() {
    let root = tempfile::tempdir().unwrap();
    let remote = Remote::new(root.path());
    let (docs, config) = docs_repo(root.path(), &remote.url);
    let calls = RefCell::new(Vec::new());
    let indexer = |dir: &Path, mode: IndexMode| {
        calls.borrow_mut().push((dir.file_name().unwrap().to_owned(), mode));
        std::fs::create_dir_all(dir.join(".codegraph")).unwrap(); // like a real index
        None
    };

    let (_, first) = sync_workspace(&config, &UserConfig::default(), &docs, &indexer).unwrap();
    assert_eq!(first[0].change(), Some(Change::Cloned));
    let (_, second) = sync_workspace(&config, &UserConfig::default(), &docs, &indexer).unwrap();
    assert_eq!(second[0].change(), Some(Change::Unchanged));

    let latest = remote.commit("feature.ts");
    let (workspace, third) = sync_workspace(&config, &UserConfig::default(), &docs, &indexer).unwrap();
    assert_eq!((third[0].change(), third[0].commit()), (Some(Change::Updated), Some(latest.as_str())));

    assert_eq!(calls.borrow().iter().map(|(_, mode)| *mode).collect::<Vec<_>>(), [IndexMode::Init, IndexMode::Sync]);
    let state: WorkspaceState =
        serde_json::from_str(&std::fs::read_to_string(workspace.join(STATE_FILE)).unwrap()).unwrap();
    assert_eq!(state.repos["acme-api"].commit, latest);
    assert!(workspace.join(".claude/settings.json").is_file());
    assert!(workspace.join(GEMINI_SETTINGS_FILE).is_file());
    assert!(workspace.join(ANTIGRAVITY_HOOKS_FILE).is_file());
    let gemini_json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(workspace.join(GEMINI_SETTINGS_FILE)).unwrap()).unwrap();
    assert!(gemini_json["hooks"]["BeforeTool"][0]["hooks"][0]["command"].as_str().unwrap().contains("guard"));
    let agy_json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(workspace.join(ANTIGRAVITY_HOOKS_FILE)).unwrap()).unwrap();
    assert!(agy_json["aiwf-guard"]["PreToolUse"][0]["hooks"][0]["command"].as_str().unwrap().contains("guard"));
}

#[test]
fn a_failed_index_is_retried_and_skipped_repos_are_never_pinned() {
    let root = tempfile::tempdir().unwrap();
    let remote = Remote::new(root.path());
    let (docs, config) = docs_repo(root.path(), &remote.url);
    let modes = RefCell::new(Vec::new());
    let failing = |_: &Path, mode: IndexMode| {
        modes.borrow_mut().push(mode);
        Some("codegraph failed".to_owned())
    };
    sync_workspace(&config, &UserConfig::default(), &docs, &failing).unwrap();
    let (workspace, results) = sync_workspace(&config, &UserConfig::default(), &docs, &failing).unwrap();
    assert_eq!(*modes.borrow(), [IndexMode::Init, IndexMode::Init], "no index yet, so it's built again");
    assert_eq!(results[0].note(), Some("codegraph failed"));

    // A dirty clone is skipped, and its HEAD is not offered as a pin.
    std::fs::write(workspace.join("acme-api/README.md"), "dirty").unwrap();
    let (_, results) = sync_workspace(&config, &UserConfig::default(), &docs, &|_, _| None).unwrap();
    assert!(results[0].is_skipped());
    let state: WorkspaceState = serde_json::from_str(&std::fs::read_to_string(workspace.join(STATE_FILE)).unwrap()).unwrap();
    assert!(!state.repos.contains_key("acme-api"));
    assert_eq!(state.skipped.get("acme-api").map(String::as_str), Some("has local changes"));
}

#[test]
fn a_running_sync_blocks_a_second_one() {
    let root = tempfile::tempdir().unwrap();
    let remote = Remote::new(root.path());
    let (docs, config) = docs_repo(root.path(), &remote.url);
    let (workspace, _) = sync_workspace(&config, &UserConfig::default(), &docs, &|_, _| None).unwrap();
    std::fs::write(workspace.join(aiwf::sync::LOCK_FILE), "123").unwrap();
    let error = sync_workspace(&config, &UserConfig::default(), &docs, &|_, _| None).unwrap_err();
    assert!(error.to_string().contains("another sync is running"), "{error}");
}

#[test]
fn never_touches_a_clone_with_local_changes() {
    let root = tempfile::tempdir().unwrap();
    let remote = Remote::new(root.path());
    let (docs, config) = docs_repo(root.path(), &remote.url);
    let (workspace, _) = sync_workspace(&config, &UserConfig::default(), &docs, &|_, _| None).unwrap();

    let clone = workspace.join("acme-api");
    std::fs::write(clone.join("README.md"), "edited by hand\n").unwrap();
    let before = git(&clone, &["rev-parse", "HEAD"]);
    remote.commit("feature.ts");

    let (_, results) = sync_workspace(&config, &UserConfig::default(), &docs, &|_, _| None).unwrap();
    assert!(results[0].is_skipped());
    assert_eq!(results[0].note(), Some("has local changes"));
    assert_eq!(git(&clone, &["rev-parse", "HEAD"]), before);
    assert_eq!(std::fs::read_to_string(clone.join("README.md")).unwrap(), "edited by hand\n");
}

#[test]
fn skips_a_clone_on_another_branch_or_remote() {
    let root = tempfile::tempdir().unwrap();
    let remote = Remote::new(root.path());
    let (docs, config) = docs_repo(root.path(), &remote.url);
    let (workspace, _) = sync_workspace(&config, &UserConfig::default(), &docs, &|_, _| None).unwrap();
    let clone = workspace.join("acme-api");

    git(&clone, &["switch", "--quiet", "-c", "experiment"]);
    let (_, results) = sync_workspace(&config, &UserConfig::default(), &docs, &|_, _| None).unwrap();
    assert_eq!(results[0].note(), Some("on branch 'experiment', expected 'main'"));

    git(&clone, &["switch", "--quiet", "main"]);
    let elsewhere = root.path().join("elsewhere.git").display().to_string();
    let (_, moved) = docs_repo(root.path(), &elsewhere);
    let (_, results) = sync_workspace(&moved, &UserConfig::default(), &docs, &|_, _| None).unwrap();
    assert_eq!(results[0].note(), Some(format!("origin is '{}', expected '{elsewhere}'", remote.url).as_str()));
}

#[test]
fn the_code_index_folder_never_counts_as_a_local_change() {
    let root = tempfile::tempdir().unwrap();
    let remote = Remote::new(root.path());
    let (docs, config) = docs_repo(root.path(), &remote.url);
    // Behaves like `codegraph init`: leaves an untracked folder in the clone.
    let indexer = |dir: &Path, _: IndexMode| {
        std::fs::create_dir_all(dir.join(".codegraph")).unwrap();
        std::fs::write(dir.join(".codegraph/codegraph.db"), "index").unwrap();
        None
    };

    sync_workspace(&config, &UserConfig::default(), &docs, &indexer).unwrap();
    let latest = remote.commit("feature.ts");
    let (_, results) = sync_workspace(&config, &UserConfig::default(), &docs, &indexer).unwrap();
    assert_eq!((results[0].change(), results[0].commit()), (Some(Change::Updated), Some(latest.as_str())));
}

#[test]
fn fetches_every_branch_and_prunes_deleted_ones_without_leaving_the_base() {
    let root = tempfile::tempdir().unwrap();
    let remote = Remote::new(root.path());
    let (docs, config) = docs_repo(root.path(), &remote.url);
    let (workspace, _) = sync_workspace(&config, &UserConfig::default(), &docs, &|_, _| None).unwrap();
    let clone = workspace.join("acme-api");

    // A branch created after the clone is readable after the next sync.
    let hotfix = remote.commit_to("uat", "hotfix.ts");
    sync_workspace(&config, &UserConfig::default(), &docs, &|_, _| None).unwrap();
    assert_eq!(git(&clone, &["rev-parse", "origin/uat"]), hotfix);
    assert_eq!(git(&clone, &["show", "origin/uat:hotfix.ts"]), "hotfix.ts");
    assert_eq!(git(&clone, &["branch", "--show-current"]), "main");

    // A branch deleted on the remote disappears.
    git(&remote.seed, &["push", "--quiet", "origin", "--delete", "uat"]);
    sync_workspace(&config, &UserConfig::default(), &docs, &|_, _| None).unwrap();
    assert_eq!(git(&clone, &["branch", "-r", "--list", "origin/uat"]), "");
}

#[test]
fn follows_a_base_branch_change_when_nothing_can_be_lost() {
    let root = tempfile::tempdir().unwrap();
    let remote = Remote::new(root.path());
    let development = remote.commit_to("development", "dev-only.ts");
    let (docs, on_main) = docs_repo(root.path(), &remote.url);
    let (workspace, _) = sync_workspace(&on_main, &UserConfig::default(), &docs, &|_, _| None).unwrap();

    // aiwf.yaml moves the repo to `development`.
    let yaml = std::fs::read_to_string(docs.join("aiwf.yaml")).unwrap();
    std::fs::write(docs.join("aiwf.yaml"), yaml.replace("baseBranch: main, language", "baseBranch: development, language")).unwrap();
    let on_development = load_workflow_config(&docs).unwrap();

    let (_, results) = sync_workspace(&on_development, &UserConfig::default(), &docs, &|_, _| None).unwrap();
    assert_eq!(results[0].change(), Some(Change::Updated), "{results:?}");
    assert_eq!(results[0].note(), Some("switched from 'main' to 'development'"));
    assert_eq!(results[0].commit(), Some(development.as_str()));
    assert_eq!(git(&workspace.join("acme-api"), &["branch", "--show-current"]), "development");
}

#[test]
fn drift_reports_moved_repos_and_which_cited_files_changed() {
    let root = tempfile::tempdir().unwrap();
    let remote = Remote::new(root.path());
    let pinned = remote.commit("boost.ts");
    let (docs, config) = docs_repo(root.path(), &remote.url);
    sync_workspace(&config, &UserConfig::default(), &docs, &|_, _| None).unwrap();

    let folder = docs.join("specs/AC-1-boost");
    std::fs::create_dir_all(folder.join("notes")).unwrap();
    std::fs::write(
        folder.join("spec.md"),
        format!("---\nkey: AC-1\ntitle: Boost\nstatus: draft\nprdOverride: test\nrepos:\n  acme-api: {{ branch: main, commit: {pinned} }}\n---\n# Boost\n"),
    )
    .unwrap();
    std::fs::write(folder.join("notes/evidence.md"), "Rule lives in `acme-api/boost.ts:1`; tests in acme-api/test/boost.spec.ts.\n").unwrap();
    assert_eq!(find_spec(&docs, "AC-1").unwrap(), folder);

    let drift = |config: &WorkflowConfig| spec_drift(config, &UserConfig::default(), &folder).unwrap().remove(0).drift;
    assert_eq!(drift(&config), Drift::Unchanged);

    remote.commit("unrelated.ts");
    std::fs::write(remote.seed.join("boost.ts"), "changed rule").unwrap();
    git(&remote.seed, &["commit", "--quiet", "-am", "change the cited file"]);
    git(&remote.seed, &["push", "--quiet", "origin", "HEAD:main"]);
    sync_workspace(&config, &UserConfig::default(), &docs, &|_, _| None).unwrap();

    assert_eq!(drift(&config), Drift::Moved { commits: 2, cited: vec!["boost.ts".to_owned()], others: 1 });

    // A clone behind its pin (another engineer synced later and wrote the spec) isn't "unchanged".
    let ahead = git(&remote.seed, &["rev-parse", "HEAD"]);
    git(&workspace_of(&config).join("acme-api"), &["reset", "--quiet", "--hard", &pinned]);
    let spec = std::fs::read_to_string(folder.join("spec.md")).unwrap().replace(&pinned, &ahead);
    std::fs::write(folder.join("spec.md"), spec).unwrap();
    assert_eq!(drift(&config), Drift::NotAhead);
}

fn workspace_of(config: &WorkflowConfig) -> PathBuf {
    aiwf::config::workspace_path(config, &UserConfig::default())
}

#[test]
fn citations_must_exist_and_mapped_files_that_changed_are_flagged() {
    let root = tempfile::tempdir().unwrap();
    let remote = Remote::new(root.path());
    let mapped = remote.commit("boost.ts");
    let (docs, config) = docs_repo(root.path(), &remote.url);
    sync_workspace(&config, &UserConfig::default(), &docs, &|_, _| None).unwrap();

    let doc = docs.join("ARCHITECTURE.md");
    std::fs::write(
        &doc,
        format!("---\nmappedAt: {{ acme-api: {mapped} }}\n---\nRule in `acme-api/boost.ts:1`; old note in acme-api/gone.ts; bad line acme-api/README.md:99; other-repo/x.ts is ignored.\n"),
    )
    .unwrap();
    std::fs::create_dir_all(docs.join("architecture")).unwrap();
    std::fs::write(docs.join("architecture/money.md"), "Detail in acme-api/ledger.ts:3.\n").unwrap();
    let render = || -> Vec<String> {
        aiwf::citations::check_citations(&config, &UserConfig::default(), &docs, &aiwf::citations::default_documents(&docs))
            .iter()
            .map(|issue| format!("{:?} {issue}", issue.level))
            .collect()
    };
    let issues = render();
    assert!(issues.iter().any(|line| line.contains("acme-api/gone.ts doesn't exist")), "{issues:#?}");
    assert!(issues.iter().any(|line| line.contains("architecture/money.md") && line.contains("ledger.ts doesn't exist")), "{issues:#?}");
    assert!(issues.iter().any(|line| line.contains("acme-api/README.md has 1 lines")), "{issues:#?}");
    assert!(!issues.iter().any(|line| line.contains("other-repo")), "{issues:#?}");
    assert!(!issues.iter().any(|line| line.starts_with("Warning")), "nothing changed yet: {issues:#?}");

    std::fs::write(remote.seed.join("boost.ts"), "new rule").unwrap();
    git(&remote.seed, &["commit", "--quiet", "-am", "change"]);
    git(&remote.seed, &["push", "--quiet", "origin", "HEAD:main"]);
    sync_workspace(&config, &UserConfig::default(), &docs, &|_, _| None).unwrap();
    let issues = render();
    assert!(issues.iter().any(|line| line.starts_with("Warning") && line.contains("acme-api/boost.ts changed since it was mapped")), "{issues:#?}");
}

#[test]
fn a_citation_naming_a_branch_is_checked_on_that_branch() {
    let root = tempfile::tempdir().unwrap();
    let remote = Remote::new(root.path());
    let hotfix = remote.commit_to("uat", "hotfix.ts");
    let (docs, config) = docs_repo(root.path(), &remote.url);
    sync_workspace(&config, &UserConfig::default(), &docs, &|_, _| None).unwrap();

    let note = docs.join("evidence.md");
    let short = &hotfix[..7];
    std::fs::write(
        &note,
        format!(
            "ok acme-api/hotfix.ts:1 (origin/uat); ok acme-api/hotfix.ts:1 (origin/uat {short});\n\
             long acme-api/hotfix.ts:5 (origin/uat); base acme-api/hotfix.ts:1; missing acme-api/hotfix.ts:1 (origin/qa)\n"
        ),
    )
    .unwrap();
    let issues: Vec<String> = aiwf::citations::check_citations(&config, &UserConfig::default(), &docs, &[note])
        .iter()
        .map(|issue| issue.to_string())
        .collect();
    assert_eq!(issues.len(), 3, "{issues:#?}");
    assert!(issues.iter().any(|line| line.contains("hotfix.ts:5 (origin/uat), but acme-api/hotfix.ts has 1 lines")), "{issues:#?}");
    assert!(issues.iter().any(|line| line.contains("hotfix.ts doesn't exist in the workspace clone")), "{issues:#?}");
    assert!(issues.iter().any(|line| line.contains("doesn't exist in origin/qa")), "{issues:#?}");
}

#[test]
fn writes_a_workspace_claude_md_that_tells_the_agent_how_to_read_each_repo() {
    let root = tempfile::tempdir().unwrap();
    let remote = Remote::new(root.path());
    let (docs, config) = docs_repo(root.path(), &remote.url);
    let indexer = |dir: &Path, _: IndexMode| {
        std::fs::create_dir_all(dir.join(".codegraph")).unwrap();
        None
    };

    let (workspace, results) = sync_workspace(&config, &UserConfig::default(), &docs, &indexer).unwrap();
    let doc = std::fs::read_to_string(workspace.join(WORKSPACE_DOC)).unwrap();
    let commit = &results[0].commit().unwrap()[..10];

    assert!(doc.starts_with("# acme agent workspace"), "{doc}");
    assert!(doc.contains(&format!("| `acme-api` | - | typescript | `main` | `{commit}` | indexed |")), "{doc}");
    assert!(doc.contains("codegraph explore -p <repo>"), "{doc}");
    assert!(doc.contains(&format!("`{}`", docs.display())), "{doc}");
    assert!(!doc.contains("{{"), "unfilled placeholder:\n{doc}");
    for filename in WORKSPACE_DOCS {
        assert_eq!(std::fs::read_to_string(workspace.join(filename)).unwrap(), doc, "{filename} must match");
    }
}

#[test]
fn doctor_reports_unreachable_repos_and_an_unsynced_workspace() {
    let root = tempfile::tempdir().unwrap();
    let remote = Remote::new(root.path());
    // aiwf's own releases come from a local repo with a newer tag, never from GitHub.
    std::fs::create_dir_all(root.path().join("aiwf-src")).unwrap();
    let releases = Remote::new(&root.path().join("aiwf-src"));
    git(&releases.seed, &["tag", "v99.0.0"]);
    git(&releases.seed, &["push", "--quiet", "origin", "v99.0.0"]);
    let user_config = root.path().join("config.yaml");
    std::fs::write(
        &user_config,
        format!("remoteRewrites:\n  - {{ from: \"{}\", to: \"{}\" }}\n", aiwf::release::SOURCE, releases.url),
    )
    .unwrap();

    let (good, _) = docs_repo(root.path(), &remote.url);
    let checks = run_doctor(Some(&good), &user_config);
    let find = |checks: &[aiwf::doctor::Check], text: &str| checks.iter().find(|check| check.message.contains(text)).cloned();
    assert_eq!(find(&checks, "repos reachable").map(|check| check.status), Some(Status::Ok), "{checks:#?}");
    assert_eq!(find(&checks, "isn't synced yet").map(|check| check.status), Some(Status::Warn), "{checks:#?}");
    assert_eq!(find(&checks, "aiwf 99.0.0 is out").map(|check| check.status), Some(Status::Warn), "{checks:#?}");
    assert_eq!(find(&checks, "no CI check").map(|check| check.status), Some(Status::Warn), "{checks:#?}");

    let missing = root.path().join("missing.git").display().to_string();
    let (bad, _) = docs_repo(root.path(), &missing);
    let checks = run_doctor(Some(&bad), &user_config);
    let unreachable = find(&checks, "acme-api: can't reach").expect("an unreachable repo is reported");
    assert_eq!(unreachable.status, Status::Fail);
    assert!(unreachable.message.contains("remoteRewrites"), "{}", unreachable.message);
}

/// A personal config that rewrites `from` to the local bare repo's folder.
fn rewriting(from: &str, to: &str) -> UserConfig {
    let yaml = format!("remoteRewrites:\n  - {{ from: \"{from}\", to: \"{to}\" }}\n");
    serde_norway::from_str(&yaml).unwrap()
}

#[test]
fn clones_through_a_personal_remote_rewrite_and_keeps_syncing() {
    let root = tempfile::tempdir().unwrap();
    let remote = Remote::new(root.path());
    // aiwf.yaml holds a canonical URL this machine can't reach; the rewrite maps it locally.
    let canonical = "git@github.com:acme/remote.git";
    let (docs, config) = docs_repo(root.path(), canonical);
    let user = rewriting("git@github.com:acme/", &format!("{}/", root.path().display()));

    let (_, first) = sync_workspace(&config, &user, &docs, &|_, _| None).unwrap();
    assert_eq!(first[0].change(), Some(Change::Cloned), "{first:?}");

    let latest = remote.commit("feature.ts");
    let (_, second) = sync_workspace(&config, &user, &docs, &|_, _| None).unwrap();
    assert_eq!((second[0].change(), second[0].commit()), (Some(Change::Updated), Some(latest.as_str())));
}

#[test]
fn accepts_a_clone_whose_origin_is_canonical_via_git_insteadof() {
    let root = tempfile::tempdir().unwrap();
    let remote = Remote::new(root.path());
    let canonical = "git@github.com:acme/remote.git";
    let (docs, config) = docs_repo(root.path(), canonical);
    let user = rewriting("git@github.com:acme/", &format!("{}/", root.path().display()));
    let (workspace, _) = sync_workspace(&config, &user, &docs, &|_, _| None).unwrap();

    // Someone using git's own rewrite instead: origin stays canonical, git maps it on fetch.
    let clone = workspace.join("acme-api");
    git(&clone, &["remote", "set-url", "origin", canonical]);
    git(&clone, &["config", &format!("url.{}.insteadOf", remote.url), canonical]);

    let (_, results) = sync_workspace(&config, &UserConfig::default(), &docs, &|_, _| None).unwrap();
    assert_eq!(results[0].change(), Some(Change::Unchanged), "{results:?}");
}

#[test]
fn a_failed_clone_without_a_rewrite_says_how_to_add_one() {
    let root = tempfile::tempdir().unwrap();
    let (docs, config) = docs_repo(root.path(), &root.path().join("missing.git").display().to_string());
    let (_, results) = sync_workspace(&config, &UserConfig::default(), &docs, &|_, _| None).unwrap();
    let note = results[0].note().unwrap_or_default();
    assert!(note.starts_with("clone failed:") && note.contains("add a remoteRewrites entry"), "{note}");
}

#[test]
fn the_sandbox_denies_writes_to_repos_except_the_index_and_reads_of_found_secrets() {
    let root = tempfile::tempdir().unwrap();
    let remote = Remote::new(root.path());
    let (docs, config) = docs_repo(root.path(), &remote.url);
    let (workspace, _) = sync_workspace(&config, &UserConfig::default(), &docs, &|_, _| None).unwrap();
    let clone = workspace.join("acme-api");
    std::fs::create_dir_all(clone.join(".codegraph")).unwrap();
    std::fs::create_dir_all(clone.join("config")).unwrap();
    std::fs::write(clone.join("config/.env.local"), "SECRET=1").unwrap();

    let (settings, _) = workspace_settings(&config, &workspace, &docs, Path::new("/bin/aiwf")).unwrap();
    let sandbox = &settings["sandbox"];
    let list = |key: &str| -> Vec<String> {
        sandbox["filesystem"][key].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_owned()).collect()
    };
    let (deny_write, deny_read) = (list("denyWrite"), list("denyRead"));
    let path = |rel: &str| clone.join(rel).display().to_string();

    assert_eq!((sandbox["enabled"].as_bool(), sandbox["allowUnsandboxedCommands"].as_bool()), (Some(true), Some(false)));
    assert_eq!(sandbox["autoAllowBashIfSandboxed"], true, "sandboxed commands run without a prompt");
    for entry in [".git", "README.md", "config"] {
        assert!(deny_write.contains(&path(entry)), "{entry} must be read-only: {deny_write:#?}");
    }
    assert!(!deny_write.contains(&path(".codegraph")), "the index stays writable");
    // Claude Code adds Edit deny rules to the sandbox's write denials, so they must spare the
    // index too: one rule over the whole repo would make CodeGraph fail to open its database.
    let edit_denials: Vec<&str> = settings["permissions"]["deny"].as_array().unwrap().iter().filter_map(|rule| rule.as_str()).collect();
    assert!(edit_denials.contains(&format!("Edit(/{})", path("README.md")).as_str()), "{edit_denials:#?}");
    assert!(edit_denials.contains(&format!("Edit(/{}/**)", path("config")).as_str()), "{edit_denials:#?}");
    let index = path(".codegraph");
    assert!(
        !edit_denials.iter().any(|rule| rule.starts_with("Edit(") && index.starts_with(rule.trim_start_matches("Edit(/").trim_end_matches(')').trim_end_matches("/**"))),
        "no Edit rule may cover {index}: {edit_denials:#?}"
    );
    assert!(deny_write.contains(&format!("{}/aiwf.yaml", docs.display())));
    // The unsandboxed docs push trusts the docs repo's remote and hooks, so the agent can't write them.
    for entry in [".git/config", ".git/hooks"] {
        assert!(deny_write.contains(&docs.join(entry).display().to_string()), "{entry}: {deny_write:#?}");
    }
    let mut expected_excluded = docs_excluded_commands(&workspace, aiwf::schema::DocsStoreKind::Git);
    expected_excluded.push(repo_add_command(&docs));
    expected_excluded.push(repo_create_command(&docs));
    assert_eq!(sandbox["excludedCommands"], serde_json::json!(expected_excluded));
    assert_eq!(docs_push_command(&workspace), format!("aiwf docs push {}/.aiwf/guard.json", workspace.display()));
    assert!(deny_read.contains(&path("config/.env.local")), "{deny_read:#?}");
    assert!(deny_read.contains(&"~/.ssh".to_owned()));
    assert!(deny_read.contains(&"~/.config/gh".to_owned()));
    assert_eq!(settings["permissions"]["disableBypassPermissionsMode"], "disable");
}

#[test]
fn settings_deny_secrets_and_code_repo_edits_by_absolute_path() {
    let root = tempfile::tempdir().unwrap();
    let (docs, config) = docs_repo(root.path(), "unused");
    let workspace = root.path().join("ws");
    let binary = Path::new("/usr/local/bin/aiwf");

    let (settings, policy) = workspace_settings(&config, &workspace, &docs, binary).unwrap();
    let ws = workspace.display();
    let deny: Vec<&str> = settings["permissions"]["deny"].as_array().unwrap().iter().filter_map(|rule| rule.as_str()).collect();
    for rule in [
        format!("Read(/{ws}/**/.env*)"),
        // The agent can't loosen its own safety settings or the config sync reads.
        format!("Edit(/{ws}/.aiwf/guard.json)"),
        format!("Edit(/{ws}/.claude/**)"),
        format!("Edit(/{}/aiwf.yaml)", docs.display()),
    ] {
        assert!(deny.contains(&rule.as_str()), "missing deny rule {rule}: {deny:#?}");
    }
    assert_eq!(settings["permissions"]["additionalDirectories"][0], docs.display().to_string());
    assert_eq!(settings["permissions"]["blockWritesOutsideWorkingDirectories"], true);
    assert_eq!(
        settings["hooks"]["PreToolUse"][0]["hooks"][0]["command"],
        format!("\"/usr/local/bin/aiwf\" guard \"{ws}/.aiwf/guard.json\"")
    );
    assert_eq!(policy.code_repos, [workspace.join("acme-api")]);
    assert_eq!((policy.docs.as_path(), policy.docs_base_branch.as_str()), (docs.as_path(), "main"));

    let inside = workspace.join("acme-api/docs");
    let error = workspace_settings(&config, &workspace, &inside, binary).unwrap_err();
    assert!(error.to_string().contains("must not live inside"), "{error}");
}

#[test]
fn project_access_rules_reach_the_settings() {
    let root = tempfile::tempdir().unwrap();
    let (docs, _) = docs_repo(root.path(), "unused");
    let file = docs.join("aiwf.yaml");
    let yaml = std::fs::read_to_string(&file).unwrap().replace(
        r#"deny: ["**/.env*"]"#,
        r#"deny: ["**/.env*", "!**/.env.example", "*.pem"]
sandbox:
  allowedDomains: ["*.example.com", acme.atlassian.net]
  excludedCommands: [gh run list --repo acme/acme-api]"#,
    );
    std::fs::write(&file, yaml).unwrap();
    let config = load_workflow_config(&docs).unwrap();
    let workspace = root.path().join("ws");
    let app = workspace.join("acme-api/app/[id]");
    std::fs::create_dir_all(&app).unwrap();
    for name in [".env", ".env.example", "page.ts"] {
        std::fs::write(app.join(name), "").unwrap();
    }

    let (settings, _) = workspace_settings(&config, &workspace, &docs, Path::new("/bin/aiwf")).unwrap();
    let list = |pointer: &str| -> Vec<&str> {
        settings.pointer(pointer).unwrap().as_array().unwrap().iter().filter_map(|value| value.as_str()).collect()
    };
    let ws = workspace.display();

    // Claude Code can't except a file from an absolute rule, so that rule becomes the files it
    // still blocks. A rule with no exception stays a glob, at any depth.
    let reads: Vec<&str> = list("/permissions/deny").into_iter().filter(|rule| rule.starts_with("Read(")).collect();
    assert_eq!(reads, [format!("Read(/{ws}/**/*.pem)"), format!(r"Read(/{ws}/acme-api/app/\[id]/.env)")]);
    let secrets: Vec<&str> = list("/sandbox/filesystem/denyRead").into_iter().filter(|path| !path.starts_with('~')).collect();
    assert_eq!(secrets, [app.join(".env").display().to_string()]);

    assert_eq!(list("/sandbox/network/allowedDomains"), ["acme.atlassian.net", "*.example.com"]);
    assert!(list("/sandbox/excludedCommands").contains(&"gh run list --repo acme/acme-api"));
    // Everything outside the sandbox asks first, except what the guard approves. So do tracker
    // writes, which the sandbox would otherwise run without a prompt.
    let docs = docs.display();
    let (tracker, outside): (Vec<&str>, Vec<&str>) =
        list("/permissions/ask").into_iter().partition(|rule| rule.starts_with("Bash(aiwf issue") || rule.starts_with("Bash(aiwf jira"));
    for write in ["comment", "transition", "create"] {
        for rule in [format!("Bash(aiwf issue {write} *)"), format!("Bash(aiwf issue * {write} *)"), format!("Bash(aiwf jira * {write} *)")] {
            assert!(tracker.contains(&rule.as_str()), "missing {rule}: {tracker:#?}");
        }
    }
    assert!(!tracker.iter().any(|rule| rule.contains("show") || rule.contains("list")), "reads don't ask: {tracker:#?}");
    assert_eq!(
        outside,
        [
            format!("Bash(aiwf repo add --docs {docs} *)"),
            format!("Bash(aiwf repo create --docs {docs} *)"),
            "Bash(gh run list --repo acme/acme-api)".to_owned(),
        ]
    );
}

#[test]
fn with_the_sandbox_off_settings_keep_the_permission_rules_and_the_hook() {
    let root = tempfile::tempdir().unwrap();
    let (docs, mut config) = docs_repo(root.path(), "unused");
    config.sandbox.enabled = false;
    let workspace = root.path().join("ws");

    let (settings, _) = workspace_settings(&config, &workspace, &docs, Path::new("/bin/aiwf")).unwrap();
    assert_eq!(settings["sandbox"], serde_json::json!({ "enabled": false }));
    let deny: Vec<&str> = settings["permissions"]["deny"].as_array().unwrap().iter().filter_map(|rule| rule.as_str()).collect();
    assert!(deny.contains(&format!("Edit(/{}/.claude/**)", workspace.display()).as_str()), "{deny:#?}");
    assert!(settings["hooks"]["PreToolUse"][0]["hooks"][0]["command"].as_str().unwrap().contains("guard"));
}

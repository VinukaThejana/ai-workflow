//! `aiwf doctor`: checks everything a person needs before `aiwf sync` and their first session,
//! and says how to fix what's missing.

use crate::config::{load_user_config, load_workflow_config, workspace_path};
use crate::git::{first_line, git};
use crate::issues::Level;
use crate::schema::{UserConfig, WorkflowConfig};
use crate::sync::{STATE_FILE, WorkspaceState};
use crate::release::{self, Version, latest_release};
use crate::validate::validate_docs_repo;
use crate::init;
use std::path::Path;
use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Ok,
    Warn,
    Fail,
}

/// One line of the report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    pub status: Status,
    pub message: String,
}

impl Check {
    fn new(status: Status, message: impl Into<String>) -> Self {
        Self { status, message: message.into() }
    }
}

/// Runs every check. With `docs`, also checks that project: its config, that every repo is
/// reachable from this machine, and the state of this person's workspace.
pub fn run_doctor(docs: Option<&Path>, user_config_path: &Path) -> Vec<Check> {
    let mut checks = vec![
        tool("git", &["--version"], Status::Fail, "git isn't installed. Install it first."),
        check_agents(),
        tool(
            "codegraph",
            &["--version"],
            Status::Warn,
            "CodeGraph isn't installed: sync will skip indexing and the agent falls back to grep.",
        ),
        check_gh(),
    ];
    // Sandbox tools matter only to a project with the sandbox on, so `check_project` checks them
    // there (as failures). Without a project, a missing one is just a warning.
    if docs.is_none() {
        checks.extend(sandbox_tools(Status::Warn));
    }
    checks.extend(codegraph_telemetry());

    let user = match load_user_config(user_config_path) {
        Ok(user) => {
            checks.push(describe_user_config(&user, user_config_path));
            user
        }
        Err(issue) => {
            checks.push(Check::new(Status::Fail, format!("personal config: {issue}")));
            UserConfig::default()
        }
    };
    checks.push(check_release(&user));

    if let Some(docs) = docs {
        checks.extend(check_project(docs, &user, user_config_path));
    }
    checks
}

fn check_project(docs: &Path, user: &UserConfig, user_config_path: &Path) -> Vec<Check> {
    let config = match load_workflow_config(docs) {
        Ok(config) => config,
        Err(issue) => return vec![Check::new(Status::Fail, format!("{}: {issue}", docs.display()))],
    };

    let mut checks = Vec::new();
    let errors: Vec<String> = validate_docs_repo(docs)
        .into_iter()
        .filter(|issue| issue.level == Level::Error)
        .map(|issue| issue.to_string())
        .collect();
    checks.push(if errors.is_empty() {
        Check::new(
            Status::Ok,
            format!("docs repo valid: {} repos, {} layers", config.repos.len(), config.layers.len()),
        )
    } else {
        Check::new(
            Status::Fail,
            format!("docs repo has {} error(s); run `aiwf validate {}`. First: {}", errors.len(), docs.display(), errors[0]),
        )
    });

    checks.extend(check_docs_files(&config, docs));
    checks.extend(check_reachable(&config, user, user_config_path));
    checks.push(check_workspace(&config, user, docs));
    checks.extend(check_hook_binary(&config, user));
    checks.push(check_tracker(&config, user));
    checks.extend(check_docs_store(&config, user, docs));
    if user.cloud {
        checks.push(Check::new(Status::Ok, "cloud session: the VM is the boundary, so the workspace sandbox stays off"));
    } else if config.sandbox.enabled {
        checks.extend(sandbox_tools(Status::Fail).into_iter().filter(|check| check.status == Status::Fail));
    } else {
        checks.push(Check::new(
            Status::Warn,
            "the workspace sandbox is off for this project (sandbox.enabled: false): Bash in the workspace can reach the network and read any file; only the permission rules and the guard hook apply",
        ));
    }
    checks
}

/// Whether this aiwf is the newest release. Never a failure: an old build still works.
fn check_release(user: &UserConfig) -> Check {
    let current = Version::current();
    match latest_release(&release::source(user)) {
        Ok(Some(latest)) if latest > current => {
            Check::new(Status::Warn, format!("aiwf {latest} is out (you have {current}): run `aiwf update`"))
        }
        Ok(Some(_)) => Check::new(Status::Ok, format!("aiwf {current} is the newest release")),
        Ok(None) => Check::new(Status::Warn, format!("no aiwf release is tagged yet, so `aiwf update` and the CI check can't install one; you have {current}")),
        Err(reason) => Check::new(Status::Warn, format!("can't check for a newer aiwf ({reason}); you have {current}")),
    }
}

/// The docs repo files a project needs beyond a valid config: the version line older builds
/// read, the architecture map the skills read, and an up-to-date CI check.
fn check_docs_files(config: &WorkflowConfig, docs: &Path) -> Vec<Check> {
    let mut checks = Vec::new();
    if config.aiwf.is_none() {
        checks.push(Check::new(
            Status::Warn,
            format!("aiwf.yaml doesn't name its aiwf version: add `aiwf: \"{}\"` at the top, so older builds stop with a clear message and CI installs this version", Version::current()),
        ));
    }
    if !docs.join("ARCHITECTURE.md").is_file() {
        checks.push(Check::new(
            Status::Warn,
            "no ARCHITECTURE.md: the skills read it before every investigation. `aiwf init` writes a skeleton to fill in",
        ));
    }
    if config.docs.store() != crate::schema::DocsStoreKind::Git {
        // No git, CI or CODEOWNERS: either local-only or a remote docs store handles approval.
        return checks;
    }
    let ci = init::scaffold(".github/workflows/docs-check.yml");
    match std::fs::read_to_string(docs.join(ci.path)) {
        Err(_) => checks.push(Check::new(Status::Warn, format!("no CI check ({}): run `aiwf init` to add it", ci.path))),
        Ok(existing) if existing.starts_with(init::MANAGED_MARKER) && existing != ci.render() => checks.push(Check::new(
            Status::Warn,
            format!("{} differs from this aiwf's copy: run `aiwf init` to refresh it", ci.path),
        )),
        Ok(existing) if !existing.starts_with(init::MANAGED_MARKER) => checks.push(Check::new(
            Status::Warn,
            format!("{} isn't aiwf's (no `{}` line), so `aiwf init` won't refresh it. If it's an old copy, delete it and run `aiwf init`", ci.path, init::MANAGED_MARKER),
        )),
        Ok(_) => {}
    }
    checks
}

/// On Linux, the tools the workspace sandbox (`failIfUnavailable`) needs to start: bubblewrap and
/// socat. A missing one is reported at `missing`. Other platforms need nothing extra.
fn sandbox_tools(missing: Status) -> Vec<Check> {
    if !cfg!(target_os = "linux") {
        return Vec::new();
    }
    let why = "isn't installed, so the workspace sandbox can't start. Projects with the sandbox on need bubblewrap and socat";
    vec![
        tool("bwrap", &["--version"], missing, &format!("bubblewrap {why}")),
        tool("socat", &["-V"], missing, &format!("socat {why}")),
    ]
}

/// The hook command in the workspace settings names an absolute `aiwf` path. If that binary moved
/// (a `cargo clean`, a reinstall elsewhere), Claude Code treats the failing hook as non-blocking and
/// the guard silently stops.
fn check_hook_binary(config: &WorkflowConfig, user: &UserConfig) -> Option<Check> {
    let settings = std::fs::read_to_string(workspace_path(config, user).join(crate::settings::SETTINGS_FILE)).ok()?;
    let value: serde_json::Value = serde_json::from_str(&settings).ok()?;
    let command = value["hooks"]["PreToolUse"][0]["hooks"][0]["command"].as_str()?;
    let binary: String = serde_json::Deserializer::from_str(command).into_iter::<String>().next()?.ok()?;
    Some(if Path::new(&binary).is_file() {
        Check::new(Status::Ok, format!("guard hook binary exists ({binary})"))
    } else {
        Check::new(Status::Fail, format!("the guard hook points at {binary}, which no longer exists; run `aiwf sync` with the installed aiwf"))
    })
}

/// Runs the active tracker's own health check. Tracker writes are optional for reading specs, so
/// missing credentials only warn; credentials the tracker refuses, or a board, team or repo it
/// can't find, fail.
pub fn check_tracker(config: &WorkflowConfig, user: &UserConfig) -> Check {
    let Some(tracker) = crate::tracker::active(config) else {
        return Check::new(Status::Ok, "no issue tracker is on for this project: skills work from pasted ticket text and list tracker to-dos");
    };
    let name = tracker.name();
    match tracker.connect(user) {
        Err(error) => Check::new(Status::Warn, format!("{name}: {error:#}. Needed for /prd, /spec and /bug-spec to read and update issues")),
        Ok(client) => match client.doctor() {
            Ok(description) => Check::new(Status::Ok, format!("{name}: {description}")),
            Err(error) => Check::new(Status::Fail, format!("{name}: {error:#}")),
        },
    }
}

/// Checks the configured docs store (`local`, `kan`, `jira`, `confluence`, `linear` or `github`).
/// Nothing extra for `git`, whose CI check is already checked above.
pub fn check_docs_store(config: &WorkflowConfig, user: &UserConfig, docs: &Path) -> Vec<Check> {
    let store = config.docs.store();
    match store {
        crate::schema::DocsStoreKind::Git => Vec::new(),
        crate::schema::DocsStoreKind::Local => vec![Check::new(
            Status::Ok,
            "docs store: local folder (no git or remote sync; approval is status: approved in-tree)",
        )],
        _ => remote_docs_checks(store, crate::docs_store::connect(config, user), docs),
    }
}

/// The checks of [`check_docs_store`] for any remote docs store `client` (or why there's none):
/// credentials + remote container, then whether `docs` has been pulled.
pub fn remote_docs_checks(
    store: crate::schema::DocsStoreKind,
    client: anyhow::Result<Box<dyn crate::docs_store::DocsBackend>>,
    docs: &Path,
) -> Vec<Check> {
    use crate::docs_store::State;
    let label = store.label();
    let mut checks = vec![match client {
        Err(error) => Check::new(Status::Fail, format!("{label} docs: {error:#}. Needed to pull and publish the documents")),
        Ok(client) => match client.doctor() {
            Ok(description) => Check::new(Status::Ok, format!("{label} docs: {description}")),
            Err(error) => Check::new(Status::Fail, format!("{label} docs: {error:#}")),
        },
    }];
    match State::load(docs, store.id()) {
        Ok(state) if state.docs.is_empty() => checks.push(Check::new(
            Status::Warn,
            format!("the docs folder has never been pulled from {label}: run `aiwf sync {}`", docs.display()),
        )),
        Ok(state) => checks.push(Check::new(Status::Ok, format!("{label} docs: {} document(s) synced", state.docs.len()))),
        Err(error) => checks.push(Check::new(Status::Fail, format!("{label} docs: {error:#}"))),
    }
    checks
}

/// Convenience wrapper for `KanDocsClient` (kept for callers/tests).
pub fn kan_docs_checks(client: anyhow::Result<crate::docs_store::kan::KanDocsClient>, docs: &Path) -> Vec<Check> {
    remote_docs_checks(
        crate::schema::DocsStoreKind::Kan,
        client.map(|client| Box::new(client) as Box<dyn crate::docs_store::DocsBackend>),
        docs,
    )
}

/// Every repo's base branch must be reachable with this person's URL (after rewrites). Repos that
/// fail for the same reason are reported on one line, so one SSH problem doesn't print 13 times.
fn check_reachable(config: &WorkflowConfig, user: &UserConfig, user_config_path: &Path) -> Vec<Check> {
    // (repo name, reason) for every repo that can't be reached.
    let failures: Vec<(String, String)> = std::thread::scope(|scope| {
        let handles: Vec<_> = config
            .repos
            .iter()
            .map(|repo| {
                scope.spawn(move || {
                    let url = user.resolve_remote(&repo.remote);
                    let probe = git(&["ls-remote", "--exit-code", "--heads", "--end-of-options", &url, &repo.base_branch], None);
                    let reason = match (probe.ok, probe.err.is_empty()) {
                        (true, _) => return None,
                        (false, true) => format!("branch '{}' not found at {url}", repo.base_branch),
                        (false, false) => format!(
                            "can't reach the remote ({}). Check your SSH access, or add a remoteRewrites entry to {}",
                            first_line(&probe.err),
                            user_config_path.display()
                        ),
                    };
                    Some((repo.name.to_string(), reason))
                })
            })
            .collect();
        handles.into_iter().filter_map(|handle| handle.join().expect("probe thread panicked")).collect()
    });

    if failures.is_empty() {
        return vec![Check::new(Status::Ok, format!("all {} repos reachable on their base branch", config.repos.len()))];
    }
    let mut by_reason: Vec<(String, Vec<String>)> = Vec::new();
    for (repo, reason) in failures {
        match by_reason.iter_mut().find(|(known, _)| *known == reason) {
            Some((_, repos)) => repos.push(repo),
            None => by_reason.push((reason, vec![repo])),
        }
    }
    by_reason
        .into_iter()
        .map(|(reason, repos)| Check::new(Status::Fail, format!("{}: {reason}", repos.join(", "))))
        .collect()
}

fn check_workspace(config: &WorkflowConfig, user: &UserConfig, docs: &Path) -> Check {
    let workspace = workspace_path(config, user);
    let state = std::fs::read_to_string(workspace.join(STATE_FILE))
        .ok()
        .and_then(|text| serde_json::from_str::<WorkspaceState>(&text).ok());
    match state {
        Some(state) => Check::new(
            Status::Ok,
            format!("workspace {} (last synced {})", workspace.display(), state.synced_at),
        ),
        None => Check::new(
            Status::Warn,
            format!("workspace {} isn't synced yet. Run `aiwf sync {}`", workspace.display(), docs.display()),
        ),
    }
}

fn describe_user_config(user: &UserConfig, path: &Path) -> Check {
    if !path.exists() {
        return Check::new(
            Status::Ok,
            format!("no personal config at {} (fine unless you reach GitHub through an SSH alias or HTTPS)", path.display()),
        );
    }
    Check::new(
        Status::Ok,
        format!(
            "personal config {}: {} rewrite(s), {} workspace override(s)",
            path.display(),
            user.remote_rewrites.len(),
            user.workspaces.len()
        ),
    )
}

fn codegraph_telemetry() -> Option<Check> {
    let output = Command::new("codegraph").args(["telemetry", "status"]).output().ok()?;
    let enabled = telemetry_enabled(&String::from_utf8_lossy(&output.stdout))?;
    Some(if enabled {
        Check::new(
            Status::Warn,
            "CodeGraph telemetry is on, and CodeGraph will index client code. If your client agreement \
             requires it, turn it off: `codegraph telemetry off`",
        )
    } else {
        Check::new(Status::Ok, "CodeGraph telemetry is off")
    })
}

/// Reads `codegraph telemetry status` output. `None` if the format isn't recognised.
pub fn telemetry_enabled(status_output: &str) -> Option<bool> {
    let line = status_output.lines().find(|line| line.trim_start().starts_with("Telemetry:"))?;
    let value = line.split_once(':')?.1.trim();
    if value.starts_with("enabled") {
        Some(true)
    } else if value.starts_with("disabled") {
        Some(false)
    } else {
        None
    }
}

/// Coding agent CLIs `aiwf` detects in `doctor`. Any one of them works with the workspace.
const KNOWN_AGENTS: &[(&str, &str)] = &[
    ("claude", "Claude Code"),
    ("gemini", "Gemini CLI"),
    ("agy", "Antigravity"),
    ("codex", "Codex"),
    ("opencode", "OpenCode"),
];

/// Checks whether at least one supported coding agent CLI is installed on PATH.
fn check_agents() -> Check {
    let found: Vec<&str> = KNOWN_AGENTS
        .iter()
        .filter(|(bin, _)| Command::new(bin).arg("--version").output().is_ok_and(|out| out.status.success()))
        .map(|(_, label)| *label)
        .collect();
    if found.is_empty() {
        Check::new(
            Status::Warn,
            "no coding agent CLI found on PATH (checked claude, gemini, agy, codex, opencode). \
             Install your preferred agent to use the workspace skills.",
        )
    } else {
        Check::new(Status::Ok, format!("agents: {}", found.join(", ")))
    }
}

/// `gh` (GitHub CLI) lets the agent open, update and read docs PRs automatically. Missing or
/// logged-out `gh` is only a warning: pushing still works and prints GitHub's create-PR link.
fn check_gh() -> Check {
    match Command::new("gh").args(["auth", "status"]).env("GH_PROMPT_DISABLED", "1").output() {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Check::new(
            Status::Warn,
            "gh (GitHub CLI) isn't installed: the agent can push docs branches, but can't open or read docs PRs automatically.",
        ),
        Err(error) => Check::new(Status::Warn, format!("can't run gh ({error})")),
        Ok(output) if output.status.success() => Check::new(Status::Ok, "gh: signed in to GitHub (docs PRs enabled)"),
        Ok(_) => Check::new(
            Status::Warn,
            "gh isn't logged in: run `gh auth login` so the agent can open and read docs PRs automatically.",
        ),
    }
}

/// `program args…` succeeded: report its first line. Missing or failing: report `missing`.
fn tool(program: &str, args: &[&str], missing_status: Status, missing: &str) -> Check {
    match Command::new(program).args(args).output() {
        Ok(output) if output.status.success() => {
            let version = String::from_utf8_lossy(&output.stdout);
            Check::new(Status::Ok, format!("{program}: {}", first_line(version.trim())))
        }
        _ => Check::new(missing_status, missing),
    }
}

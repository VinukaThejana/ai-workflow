//! `aiwf doctor`: checks everything a person needs before `aiwf sync` and their first session,
//! and says how to fix what's missing.

use crate::config::{load_user_config, load_workflow_config, workspace_path};
use crate::git::{first_line, git};
use crate::issues::Level;
use crate::schema::{UserConfig, WorkflowConfig};
use crate::sync::{STATE_FILE, WorkspaceState};
use crate::validate::validate_specs_repo;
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

/// Runs every check. With `specs`, also checks that project: its config, that every repo is
/// reachable from this machine, and the state of this person's workspace.
pub fn run_doctor(specs: Option<&Path>, user_config_path: &Path) -> Vec<Check> {
    let mut checks = vec![
        tool("git", &["--version"], Status::Fail, "git isn't installed. Install it first."),
        tool("claude", &["--version"], Status::Warn, "Claude Code isn't installed. You need it to use the workspace skills."),
        tool(
            "codegraph",
            &["--version"],
            Status::Warn,
            "CodeGraph isn't installed: sync will skip indexing and the agent falls back to grep.",
        ),
    ];
    // Sandbox tools matter only to a project with the sandbox on, so `check_project` checks them
    // there (as failures). Without a project, a missing one is just a warning.
    if specs.is_none() {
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

    if let Some(specs) = specs {
        checks.extend(check_project(specs, &user, user_config_path));
    }
    checks
}

fn check_project(specs: &Path, user: &UserConfig, user_config_path: &Path) -> Vec<Check> {
    let config = match load_workflow_config(specs) {
        Ok(config) => config,
        Err(issue) => return vec![Check::new(Status::Fail, format!("{}: {issue}", specs.display()))],
    };

    let mut checks = Vec::new();
    let errors: Vec<String> = validate_specs_repo(specs)
        .into_iter()
        .filter(|issue| issue.level == Level::Error)
        .map(|issue| issue.to_string())
        .collect();
    checks.push(if errors.is_empty() {
        Check::new(
            Status::Ok,
            format!("specs folder valid: {} repos, {} layers", config.repos.len(), config.layers.len()),
        )
    } else {
        Check::new(
            Status::Fail,
            format!("specs folder has {} error(s); run `aiwf validate {}`. First: {}", errors.len(), specs.display(), errors[0]),
        )
    });

    checks.extend(check_reachable(&config, user, user_config_path));
    checks.push(check_workspace(&config, user, specs));
    checks.extend(check_hook_binary(&config, user));
    checks.push(check_jira(&config, user));
    if config.sandbox.enabled {
        checks.extend(sandbox_tools(Status::Fail).into_iter().filter(|check| check.status == Status::Fail));
    } else {
        checks.push(Check::new(
            Status::Warn,
            "the workspace sandbox is off for this project (sandbox.enabled: false): Bash in the workspace can reach the network and read any file; only the permission rules and the guard hook apply",
        ));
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

/// Jira writes are optional for reading specs, so missing credentials only warn.
fn check_jira(config: &WorkflowConfig, user: &UserConfig) -> Check {
    if !config.jira.enabled {
        return Check::new(Status::Ok, "Jira is off for this project: skills work from pasted ticket text and list Jira to-dos");
    }
    match crate::jira::Jira::connect(config, user) {
        Err(error) => Check::new(Status::Warn, format!("Jira: {error:#}. Needed for /prd, /spec and ticket pushes")),
        Ok(client) => match client.myself() {
            Ok(name) => Check::new(Status::Ok, format!("Jira: signed in to {} as {name}", config.jira.site)),
            Err(error) => Check::new(Status::Fail, format!("Jira: {error:#}")),
        },
    }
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

fn check_workspace(config: &WorkflowConfig, user: &UserConfig, specs: &Path) -> Check {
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
            format!("workspace {} isn't synced yet. Run `aiwf sync {}`", workspace.display(), specs.display()),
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

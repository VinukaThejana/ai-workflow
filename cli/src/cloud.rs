//! Claude Code cloud sessions (claude.ai/code, `claude --cloud`, and the sessions Claude Duet
//! starts): a throwaway VM where the attached repos are already cloned side by side.
//!
//! Such a session ignores each repo's `.claude/settings.json` once it has several repos, but it
//! reads the VM's own `~/.claude/settings.json`. So aiwf puts its rules there, in two steps:
//! 1. The environment's setup script runs `aiwf cloud install` before Claude Code starts. It adds
//!    the guard and the session-start hook ([`bootstrap_settings`]).
//! 2. That hook runs `aiwf cloud start`: it finds the docs repo ([`locate`]), syncs the workspace
//!    around it, and every sync adds the project's own rules ([`workspace_permissions`]).
//!
//! Until the first sync writes the guard's policy, the guard refuses every shell command.
//!
//! The VM is the boundary here, not Claude Code's sandbox, which stays off ([`crate::sync`]).

use crate::config::CONFIG_FILE;
use crate::schema::{RemoteRewrite, RemoteUrl, Text, UserConfig};
use crate::settings::{SETTINGS_FILE, tracker_write_commands, write_json};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// The VM's own Claude Code settings, which every session in it reads.
pub const USER_SETTINGS_FILE: &str = "~/.claude/settings.json";
/// Names the docs folder when no attached repo holds `aiwf.yaml` (a remote docs store).
pub const DOCS_VAR: &str = "AIWF_DOCS";
/// Where `aiwf cloud start` records the session, beside the personal config.
const SESSION_FILE: &str = "cloud.json";
/// The most of a sync report handed to Claude; Claude Code caps a hook's context.
const REPORT_LIMIT: usize = 8000;

/// Whether this process runs in a cloud session's VM. Claude Code sets the variable there and
/// never locally; the setup script exports it itself.
pub fn in_cloud() -> bool {
    std::env::var("CLAUDE_CODE_REMOTE").is_ok_and(|value| value == "true")
}

/// The project a cloud VM works on, recorded by `aiwf cloud start` for every later command.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudSession {
    pub project: String,
    /// The folder holding the attached clones. It replaces `workspace` from `aiwf.yaml`.
    pub workspace: PathBuf,
}

impl CloudSession {
    /// The recorded session, or `None` before the first `aiwf cloud start`.
    pub fn load(user_config_path: &Path) -> Option<Self> {
        let text = std::fs::read_to_string(user_config_path.with_file_name(SESSION_FILE)).ok()?;
        serde_json::from_str(&text).ok()
    }

    pub fn save(&self, user_config_path: &Path) -> Result<()> {
        write_json(&user_config_path.with_file_name(SESSION_FILE), &serde_json::to_value(self)?)
    }
}

/// Adapts a personal config to a cloud VM: GitHub over HTTPS, since the VM has no SSH key and its
/// proxy signs in for git, and the workspace the session recorded. The person's own rewrites
/// still win.
pub fn adapt_user_config(user: &mut UserConfig, session: Option<&CloudSession>) {
    user.cloud = true;
    let https = ["git@github.com:", "ssh://git@github.com/"].map(|from| RemoteRewrite {
        from: Text::try_from(from.to_owned()).expect("a non-empty prefix"),
        to: RemoteUrl::try_from("https://github.com/".to_owned()).expect("a valid URL"),
    });
    // First, because of two equally long prefixes the later one wins.
    user.remote_rewrites.splice(0..0, https);
    if let Some(session) = session
        && let Ok(workspace) = Text::try_from(session.workspace.display().to_string())
    {
        user.workspaces.insert(session.project.clone(), workspace);
    }
}

/// Where a session's docs folder and workspace are.
#[derive(Debug, PartialEq, Eq)]
pub struct Layout {
    pub docs: PathBuf,
    pub workspace: PathBuf,
}

/// Finds the docs folder from where the session `start`s: that folder, or the one clone in it with
/// an `aiwf.yaml`, else `fallback` ([`DOCS_VAR`]). The workspace is the folder holding the clones:
/// `start` itself with several repos attached, or its parent when `start` is the only clone.
pub fn locate(start: &Path, fallback: Option<&Path>) -> Result<Layout> {
    let has_config = |dir: &Path| dir.join(CONFIG_FILE).is_file();
    let workspace = match start.parent() {
        Some(parent) if start.join(".git").exists() => parent,
        _ => start,
    }
    .to_path_buf();

    if has_config(start) {
        return Ok(Layout { docs: start.to_path_buf(), workspace });
    }
    let entries = std::fs::read_dir(start).with_context(|| format!("can't read {}", start.display()))?;
    let mut found: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).filter(|path| has_config(path)).collect();
    found.sort();
    match (found.as_slice(), fallback) {
        ([docs], _) => Ok(Layout { docs: docs.clone(), workspace }),
        ([], Some(docs)) if has_config(docs) => Ok(Layout { docs: docs.to_path_buf(), workspace }),
        ([], Some(docs)) => bail!("${DOCS_VAR} is {}, which has no {CONFIG_FILE}", docs.display()),
        ([], None) => bail!(
            "no attached repo has an {CONFIG_FILE}. Attach the project's docs repo, or, if its docs live in a remote \
             store, have the setup script write {CONFIG_FILE} to a folder and set ${DOCS_VAR} to it"
        ),
        (several, _) => bail!(
            "several attached repos have an {CONFIG_FILE} ({}); attach one project's docs repo per session",
            several.iter().map(|path| path.display().to_string()).collect::<Vec<_>>().join(", ")
        ),
    }
}

/// The settings that must be in place before Claude Code starts: the guard, the hook that sets up
/// the workspace, and `ask` rules for every write that leaves the VM. `binary` is this `aiwf`.
pub fn bootstrap_settings(binary: &Path) -> Value {
    let binary = serde_json::to_string(&binary.display().to_string()).expect("a string serializes");
    let hook = |action: &str| json!({ "type": "command", "command": format!("{binary} cloud {action}") });
    let ask: Vec<String> = tracker_write_commands()
        .chain(["aiwf docs publish *", "aiwf repo add *", "aiwf repo create *"].map(ToOwned::to_owned))
        .map(|command| format!("Bash({command})"))
        .collect();
    json!({
        "hooks": {
            "SessionStart": [{ "matcher": "startup|resume", "hooks": [hook("start")] }],
            "PreToolUse": [{ "matcher": "Bash", "hooks": [hook("guard")] }],
        },
        "permissions": {
            "deny": [format!("Edit({USER_SETTINGS_FILE})"), "Edit(~/.config/aiwf/**)"],
            "ask": ask,
            "disableBypassPermissionsMode": "disable",
        },
    })
}

/// The permission rules the last sync wrote for `workspace`, to add to the VM's settings.
pub fn workspace_permissions(workspace: &Path) -> Result<Value> {
    let path = workspace.join(SETTINGS_FILE);
    let text = std::fs::read_to_string(&path).with_context(|| format!("can't read {}", path.display()))?;
    let settings: Value = serde_json::from_str(&text).with_context(|| format!("{} isn't valid JSON", path.display()))?;
    Ok(json!({ "permissions": settings["permissions"] }))
}

/// Adds `settings` to the JSON file at `path`, keeping everything already there. Refuses a file it
/// can't parse instead of replacing it.
pub fn add_settings(path: &Path, settings: &Value) -> Result<()> {
    let mut current = match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text).with_context(|| format!("{} isn't valid JSON", path.display()))?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => json!({}),
        Err(error) => return Err(error).with_context(|| format!("can't read {}", path.display())),
    };
    merge(&mut current, settings);
    write_json(path, &current)
}

/// Merges `added` into `current`: objects key by key, lists by appending what's missing, and
/// anything else by replacing it. Merging the same settings twice changes nothing.
fn merge(current: &mut Value, added: &Value) {
    match (current, added) {
        (Value::Object(current), Value::Object(added)) => {
            for (key, value) in added {
                merge(current.entry(key).or_insert(Value::Null), value);
            }
        }
        (Value::Array(current), Value::Array(added)) => {
            for value in added {
                if !current.contains(value) {
                    current.push(value.clone());
                }
            }
        }
        (current, added) => *current = added.clone(),
    }
}

/// The session-start hook's answer: what Claude must know first, and a rescan so it sees the
/// skills the sync just installed. `outcome` is the workspace and its sync report, or why there's
/// no workspace.
pub fn start_response(outcome: Result<(&Path, &str), String>) -> Value {
    let context = match outcome {
        Ok((workspace, report)) => {
            let report: String = report.chars().take(REPORT_LIMIT).collect();
            format!(
                "This session is an aiwf workspace. Read {}/CLAUDE.md before anything else and follow it.\n\n\
                 The workspace was just synced:\n{report}",
                workspace.display()
            )
        }
        Err(reason) => format!(
            "aiwf couldn't set up this workspace: {reason}\n\nIts guard refuses every shell command until that's \
             fixed. Tell the engineer the reason above and stop; don't work around it."
        ),
    };
    json!({
        "hookSpecificOutput": {
            "hookEventName": "SessionStart",
            "reloadSkills": true,
            "additionalContext": context,
        },
    })
}

//! The agent settings and hooks `aiwf sync` writes into a workspace:
//! - `.claude/settings.json` (Claude Code: OS sandbox, permission denials, `PreToolUse` hook)
//! - `.gemini/settings.json` (Gemini CLI: `BeforeTool` hook backed by `aiwf guard`)
//! - `.agents/hooks.json` (Antigravity: `PreToolUse` hook backed by `aiwf guard`)
//! - `.aiwf/guard.json` (shared guard policy read by `aiwf guard` and `aiwf docs`)

use crate::config::CONFIG_FILE;
use crate::deny::DenyRules;
use crate::guard::{GuardPolicy, TRACKER_WRITES};
use crate::paths::absolute;
use crate::schema::{DocsStoreKind, WorkflowConfig};
use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// Where the workspace's Claude Code settings live.
pub const SETTINGS_FILE: &str = ".claude/settings.json";
/// Where the workspace's Gemini CLI settings live.
pub const GEMINI_SETTINGS_FILE: &str = ".gemini/settings.json";
/// Where the workspace's Antigravity hooks live.
pub const ANTIGRAVITY_HOOKS_FILE: &str = ".agents/hooks.json";
/// Where the guard reads its policy from.
pub const POLICY_FILE: &str = ".aiwf/guard.json";

/// Builds the workspace settings and guard policy. The boundary is Claude Code's **sandbox**,
/// enforced by the OS (bubblewrap on Linux, Seatbelt on macOS) for Bash and everything it starts:
/// - writes: the workspace and docs repo only, and within them nothing in a code repo except its
///   `.codegraph/` index, and nothing sync owns (state, policy, settings, skills, `aiwf.yaml`),
///   nor the docs repo's `.git/config` and `.git/hooks`, which the unsandboxed push trusts;
/// - reads: not the secret files found in the clones, nor `~/.ssh`, `~/.aws`, `~/.gnupg`,
///   `~/.config/gh` or the personal aiwf config;
/// - network: the active issue tracker's API hosts ([`crate::tracker::TrackerBackend::allowed_domains`]),
///   a remote docs store's API host ([`crate::docs_store::host`]) and the project's
///   `sandbox.allowedDomains`. Any other host is up to the permission mode (Manual asks): only a
///   person's own settings can refuse them all (`strictAllowlist`), and that also ignores this list;
/// - no unsandboxed fallback, and no bypass-permissions mode. The exceptions are the exact
///   `aiwf docs <sync|fetch|pull|push|pr|pr-view> <policy>` calls ([`crate::docs`]; with a
///   remote docs store, `<sync|fetch|pull|push|publish>`, [`crate::docs_store`]) and
///   `aiwf repo <add|create> --docs <docs> …` ([`crate::repo`]), and the project's
///   `sandbox.excludedCommands`. Each one the guard doesn't approve has an `ask` rule, so the
///   engineer confirms the exact command;
/// - no prompts for sandboxed commands (`autoAllowBashIfSandboxed`): the sandbox is what keeps
///   them in bounds. Tracker writes are the exception, with `ask` rules of their own.
///
/// With `sandbox.enabled: false` in `aiwf.yaml` the block is `{ "enabled": false }`, and only
/// the permission rules and the hook below remain.
///
/// Permission deny rules repeat the read and edit limits for Claude's own Read and Edit tools,
/// which the sandbox doesn't cover. Claude Code also adds Edit deny rules to the sandbox's write
/// denials, so they're built from the same per-entry list: a rule over a whole repo would make
/// its `.codegraph/` index read-only and break every CodeGraph query. The Bash guard hook is advisory: it explains common blocked
/// commands early, but it's string parsing, not a boundary. It also approves the workflow's own
/// commands, which matters most with the sandbox off, when nothing is auto-allowed.
///
/// `guard_binary` is the absolute path of the `aiwf` binary the hook runs.
pub fn workspace_settings(
    config: &WorkflowConfig,
    workspace: &Path,
    docs_root: &Path,
    guard_binary: &Path,
) -> Result<(Value, GuardPolicy)> {
    let docs = absolute(docs_root);
    let code_repos: Vec<_> = config.repos.iter().map(|repo| workspace.join(&*repo.name)).collect();

    if let Some(repo) = code_repos.iter().find(|repo| docs.starts_with(repo)) {
        bail!("the docs repo ({}) must not live inside the code repo {}", docs.display(), repo.display());
    }

    let store = config.docs.store();
    let policy = GuardPolicy {
        workspace: workspace.to_path_buf(),
        code_repos,
        docs: docs.clone(),
        docs_base_branch: config.docs.base_branch().map_or_else(String::new, ToString::to_string),
        docs_store: store,
        deny: config.deny.iter().map(ToString::to_string).collect(),
    };

    // Files sync owns. The agent must not edit them, or it could loosen its own safety settings
    // (the guard policy, these settings, the skills) or rewrite the config sync reads next time.
    let mut protected = vec![
        workspace.join(".aiwf/guard.json"),
        workspace.join(".aiwf/state.json"),
        workspace.join(".aiwf/skills.json"),
        workspace.join(".aiwf/reference/**"),
        workspace.join(".claude/**"),
        workspace.join(".gemini/**"),
        workspace.join(".agents/**"),
        workspace.join("CLAUDE.md"),
        workspace.join("GEMINI.md"),
        workspace.join("AGENTS.md"),
        docs.join(CONFIG_FILE),
        // `aiwf docs` runs git/gh here outside the sandbox: the agent mustn't set its remote,
        // SSH command or hooks.
        docs.join(".git/config"),
        docs.join(".git/hooks/**"),
    ];
    if store.is_remote() {
        // The sync state and approved snapshots only `aiwf docs pull`/`publish` may write: the
        // approval gate trusts them.
        protected.push(docs.join(format!("{}/**", crate::docs_store::META_DIR)));
    }

    let locked = locked_repo_entries(&policy.code_repos);
    let rules = DenyRules::new(&policy.deny);
    let files = clone_files(workspace, &policy.code_repos);
    let secrets: Vec<PathBuf> = files.iter().filter(|file| rules.blocks(file)).map(|file| workspace.join(file)).collect();

    // `//` makes a permission path absolute (a single `/` is relative to the settings file).
    let deny: Vec<String> = rules
        .without_exceptions(&files)
        .into_iter()
        .map(|pattern| format!("Read(/{})", workspace.join(pattern).display()))
        .chain(locked.iter().map(|entry| match entry.is_dir {
            true => format!("Edit(/{}/**)", entry.path.display()),
            false => format!("Edit(/{})", entry.path.display()),
        }))
        .chain(protected.iter().map(|path| format!("Edit(/{})", path.display())))
        .collect();

    let mut excluded = docs_excluded_commands(workspace, store);
    excluded.extend([repo_add_command(&docs), repo_create_command(&docs)]);
    excluded.extend(config.sandbox.excluded_commands.iter().map(ToString::to_string));

    // An excluded command goes through the permission mode, which may run it unasked. An `ask`
    // rule prompts even in auto mode, and whatever an allow rule or a hook says, so every one
    // the guard doesn't approve gets one.
    let approved: Vec<String> =
        auto_approved_docs_subcommands(store).iter().map(|sub| docs_command(workspace, sub)).collect();
    let ask: Vec<String> = excluded
        .iter()
        .filter(|command| !approved.contains(command))
        .cloned()
        .chain(tracker_write_commands())
        .map(|command| format!("Bash({command})"))
        .collect();

    let sandbox = match config.sandbox.enabled {
        true => sandbox(config, &secrets, &locked, &protected, &excluded),
        false => json!({ "enabled": false }),
    };

    let quote = |path: &Path| serde_json::to_string(&path.display().to_string()).expect("a string serializes");
    let command = format!("{} guard {}", quote(guard_binary), quote(&workspace.join(POLICY_FILE)));

    let settings = json!({
        "sandbox": sandbox,
        "permissions": {
            "deny": deny,
            "ask": ask,
            "additionalDirectories": [docs.display().to_string()],
            "blockWritesOutsideWorkingDirectories": true,
            "disableBypassPermissionsMode": "disable",
        },
        "hooks": {
            "PreToolUse": [{ "matcher": "Bash", "hooks": [{ "type": "command", "command": command }] }],
        },
    });
    Ok((settings, policy))
}

/// Folders inside a repo that stay writable in the sandbox: the code index, which CodeGraph
/// writes even to answer a query.
pub(crate) const WRITABLE_IN_REPO: &[&str] = &[".codegraph"];

/// Home paths no sandboxed command or guarded read may access.
pub(crate) const PRIVATE_HOME_PATHS: &[&str] = &["~/.ssh", "~/.aws", "~/.gnupg", "~/.config/aiwf", "~/.config/gh"];

/// A top-level entry of a code repo that nothing in the workspace may write.
struct LockedEntry {
    path: PathBuf,
    is_dir: bool,
}

/// Every top-level entry of each cloned repo except those in [`WRITABLE_IN_REPO`], sorted per
/// repo. Repos not cloned yet have none. Sync regenerates the settings every run, so new
/// entries are picked up then.
fn locked_repo_entries(code_repos: &[PathBuf]) -> Vec<LockedEntry> {
    let mut locked = Vec::new();
    for repo in code_repos {
        let Ok(entries) = std::fs::read_dir(repo) else { continue };
        let mut repo_entries: Vec<LockedEntry> = entries
            .flatten()
            .filter(|entry| !WRITABLE_IN_REPO.iter().any(|keep| entry.file_name().as_os_str() == *keep))
            .map(|entry| LockedEntry { is_dir: entry.file_type().is_ok_and(|kind| kind.is_dir()), path: entry.path() })
            .collect();
        repo_entries.sort_by(|a, b| a.path.cmp(&b.path));
        locked.extend(repo_entries);
    }
    locked
}

/// The `aiwf docs` subcommands of a git docs repo, allowed outside the sandbox and auto-approved
/// by the guard when given the exact policy path.
pub const DOCS_SUBCOMMANDS: &[&str] = &["sync", "fetch", "pull", "push", "pr", "pr-view"];

/// The `aiwf docs` subcommands of a remote docs store (Kan, Jira, Confluence, Linear, GitHub
/// Issues), allowed outside the sandbox. `push` is another name for `publish`.
pub const REMOTE_DOCS_SUBCOMMANDS: &[&str] = &["sync", "fetch", "pull", "push", "publish"];

/// Alias kept for callers written before `0.8.0`.
pub const KAN_DOCS_SUBCOMMANDS: &[&str] = REMOTE_DOCS_SUBCOMMANDS;

/// The `aiwf docs` subcommands a store runs outside the sandbox.
pub fn docs_subcommands(store: DocsStoreKind) -> &'static [&'static str] {
    match store {
        DocsStoreKind::Git => DOCS_SUBCOMMANDS,
        DocsStoreKind::Local => &["sync"],
        _ => REMOTE_DOCS_SUBCOMMANDS,
    }
}

/// The ones the guard approves without asking. A git push only proposes a change, which a PR
/// review approves; a remote publish rewrites the team's remote records (and withdraws approvals),
/// so the engineer confirms each one, like every other tracker write.
pub fn auto_approved_docs_subcommands(store: DocsStoreKind) -> &'static [&'static str] {
    match store {
        DocsStoreKind::Git => DOCS_SUBCOMMANDS,
        DocsStoreKind::Local => &["sync"],
        _ => &["sync", "fetch", "pull"],
    }
}

/// The exact command the agent runs to push the docs repo.
pub fn docs_push_command(workspace: &Path) -> String {
    docs_command(workspace, "push")
}

fn docs_command(workspace: &Path, sub: &str) -> String {
    format!("aiwf docs {sub} {}", workspace.join(POLICY_FILE).display())
}

/// Every exact `aiwf docs` command listed in `sandbox.excludedCommands`. Each one takes only the
/// write-locked policy file path, so nothing the agent writes can steer its target repo, remote
/// or board.
pub fn docs_excluded_commands(workspace: &Path, store: DocsStoreKind) -> Vec<String> {
    docs_subcommands(store).iter().map(|sub| docs_command(workspace, sub)).collect()
}

/// The `aiwf repo add` pattern listed in `sandbox.excludedCommands` so the agent can propose adding
/// a missing repo to `aiwf.yaml` and syncing it in one step. Unlike `aiwf docs`, the guard never
/// auto-approves this command, so it gets an `ask` rule and the engineer approves the exact URL.
/// Without the trailing ` *`, Claude Code would match only the command with no arguments.
pub fn repo_add_command(docs: &Path) -> String {
    format!("aiwf repo add --docs {} *", docs.display())
}

/// The `aiwf repo create` pattern listed in `sandbox.excludedCommands` so the agent can propose
/// creating a new GitHub repo (private by default) via `gh`, adding it to `aiwf.yaml`, and syncing
/// it in one step. Asks the engineer first, like [`repo_add_command`].
pub fn repo_create_command(docs: &Path) -> String {
    format!("aiwf repo create --docs {} *", docs.display())
}

/// Patterns for every `aiwf issue` write, with and without `--docs`, under both its names. The
/// sandbox reaches the tracker and runs its commands without a prompt, so without an `ask` rule
/// the agent could write to the tracker unasked.
pub(crate) fn tracker_write_commands() -> impl Iterator<Item = String> {
    ["issue", "jira"].into_iter().flat_map(|name| {
        TRACKER_WRITES.iter().flat_map(move |write| [format!("aiwf {name} {write} *"), format!("aiwf {name} * {write} *")])
    })
}

/// The `sandbox` block. Write denials are the locked repo entries plus the files sync owns, and
/// secret reads are the concrete files the deny patterns block, so the rules rely only on plain
/// path denials, never on glob support. Sync regenerates it every run.
fn sandbox(
    config: &WorkflowConfig,
    secrets: &[PathBuf],
    locked: &[LockedEntry],
    protected: &[PathBuf],
    excluded: &[String],
) -> Value {
    let mut deny_write: Vec<String> = locked.iter().map(|entry| entry.path.display().to_string()).collect();
    deny_write.extend(protected.iter().map(|path| path.display().to_string().trim_end_matches("/**").to_owned()));

    let mut deny_read: Vec<String> = secrets.iter().map(|path| path.display().to_string()).collect();
    deny_read.extend(PRIVATE_HOME_PATHS.iter().map(|path| (*path).to_owned()));

    let mut allowed_domains: Vec<String> = crate::tracker::active(config).map(|tracker| tracker.allowed_domains()).unwrap_or_default();
    if let Some(host) = crate::docs_store::host(config)
        && !allowed_domains.contains(&host)
    {
        allowed_domains.push(host);
    }
    for domain in &config.sandbox.allowed_domains {
        if !allowed_domains.iter().any(|allowed| **allowed == **domain) {
            allowed_domains.push(domain.to_string());
        }
    }

    json!({
        "enabled": true,
        "failIfUnavailable": true,
        "allowUnsandboxedCommands": false,
        "autoAllowBashIfSandboxed": true,
        "excludedCommands": excluded,
        "filesystem": { "denyWrite": deny_write, "denyRead": deny_read },
        "network": { "allowedDomains": allowed_domains },
    })
}

/// Every file in the clones, relative to the workspace and sorted. `.git` and the code index are
/// skipped.
fn clone_files(workspace: &Path, code_repos: &[PathBuf]) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut stack: Vec<PathBuf> = code_repos.iter().filter(|repo| repo.is_dir()).cloned().collect();
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name();
            if name == ".git" || name == ".codegraph" {
                continue;
            }
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => stack.push(path),
                Ok(_) => found.extend(path.strip_prefix(workspace).map(Path::to_path_buf)),
                Err(_) => {}
            }
        }
    }
    found.sort();
    found
}

/// Builds `.gemini/settings.json` for Gemini CLI, wiring `aiwf guard` into `BeforeTool` for
/// shell commands and file reads/writes.
pub fn gemini_settings(workspace: &Path, guard_binary: &Path) -> Value {
    let command = guard_hook_command(workspace, guard_binary);
    json!({
        "hooks": {
            "BeforeTool": [{
                "matcher": "run_shell_command|write_file|replace|read_file",
                "hooks": [{
                    "name": "aiwf-guard",
                    "type": "command",
                    "command": command,
                }],
            }],
        },
    })
}

/// Builds `.agents/hooks.json` for Antigravity, wiring `aiwf guard` into `PreToolUse` for shell
/// commands and file reads/writes.
pub fn antigravity_hooks(workspace: &Path, guard_binary: &Path) -> Value {
    let command = guard_hook_command(workspace, guard_binary);
    json!({
        "aiwf-guard": {
            "PreToolUse": [{
                "matcher": "run_command|write_file|edit_file|read_file",
                "hooks": [{
                    "type": "command",
                    "command": command,
                }],
            }],
        },
    })
}

fn guard_hook_command(workspace: &Path, guard_binary: &Path) -> String {
    let quote = |path: &Path| serde_json::to_string(&path.display().to_string()).expect("a string serializes");
    format!("{} guard {}", quote(guard_binary), quote(&workspace.join(POLICY_FILE)))
}

/// Writes `.claude/settings.json`, `.gemini/settings.json`, `.agents/hooks.json` and
/// `.aiwf/guard.json` into the workspace.
pub fn write_workspace_settings(config: &WorkflowConfig, workspace: &Path, docs_root: &Path) -> Result<()> {
    if config.docs.is_remote() {
        // The sandbox write-locks it, so it must exist before the agent's first session.
        let meta = docs_root.join(crate::docs_store::META_DIR);
        std::fs::create_dir_all(&meta).with_context(|| format!("can't create {}", meta.display()))?;
    }
    let binary = std::env::current_exe().context("can't locate the aiwf binary for the guard hook")?;
    let (settings, policy) = workspace_settings(config, workspace, docs_root, &binary)?;
    write_json(&workspace.join(SETTINGS_FILE), &settings)?;
    write_json(&workspace.join(GEMINI_SETTINGS_FILE), &gemini_settings(workspace, &binary))?;
    write_json(&workspace.join(ANTIGRAVITY_HOOKS_FILE), &antigravity_hooks(workspace, &binary))?;
    write_json(&workspace.join(POLICY_FILE), &serde_json::to_value(&policy)?)
}

/// Pretty-prints `value` to `path`, creating parent folders.
pub(crate) fn write_json(path: &Path, value: &Value) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).with_context(|| format!("can't create {}", parent.display()))?;
    }
    std::fs::write(path, format!("{}\n", serde_json::to_string_pretty(value)?))
        .with_context(|| format!("can't write {}", path.display()))
}

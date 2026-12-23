//! The workspace instruction files (`AGENTS.md`, `CLAUDE.md`, `GEMINI.md`) `aiwf sync` writes at
//! the workspace root so any coding agent gets the same rules, repos, layers and CodeGraph usage.

use crate::schema::WorkflowConfig;
use crate::sync::WorkspaceState;
use anyhow::{Context, Result};
use std::path::Path;

/// The generated Claude Code instruction file (kept as a public constant for callers/tests).
pub const WORKSPACE_DOC: &str = "CLAUDE.md";
/// Every instruction filename written at the workspace root:
/// - `AGENTS.md` (cross-agent standard: Codex, Cursor, OpenCode, Antigravity, Copilot…)
/// - `CLAUDE.md` (Claude Code)
/// - `GEMINI.md` (Gemini CLI, Antigravity)
pub const WORKSPACE_DOCS: &[&str] = &["AGENTS.md", "CLAUDE.md", "GEMINI.md"];

const TEMPLATE: &str = include_str!("../../templates/workspace-CLAUDE.md");

/// Renders the workspace `CLAUDE.md` from the config, the latest sync state, and which clones
/// have a CodeGraph index on disk.
pub fn render_workspace_doc(config: &WorkflowConfig, workspace: &Path, docs: &Path, state: &WorkspaceState) -> String {
    let mut repos = String::from("| Repo | Role | Language | Base branch | Commit | Index |\n|---|---|---|---|---|---|\n");
    for repo in config.repos.iter() {
        let commit = state.repos.get(&*repo.name).map_or("not cloned", |repo| &repo.commit[..repo.commit.len().min(10)]);
        let indexed = workspace.join(&*repo.name).join(".codegraph").is_dir();
        repos.push_str(&format!(
            "| `{}` | {} | {} | `{}` | `{}` | {} |\n",
            repo.name,
            repo.role.as_deref().unwrap_or("-"),
            repo.language,
            repo.base_branch,
            commit,
            if indexed { "indexed" } else { "*not indexed*" },
        ));
    }

    let mut layers = String::from("| Layer | Repos | Contract | Ticket title |\n|---|---|---|---|\n");
    for layer in config.layers.iter() {
        let owners: Vec<String> = layer.repos.iter().map(|repo| format!("`{repo}`")).collect();
        layers.push_str(&format!(
            "| `{}`: {} | {} | {} | `{}` |\n",
            layer.id,
            layer.name,
            owners.join(", "),
            layer.contract,
            layer.surface
        ));
    }

    crate::skills::store_blocks(TEMPLATE, config.docs.store())
        .replace("{{project}}", &config.project)
        .replace("{{docs}}", &docs.display().to_string())
        .replace("{{workspace}}", &workspace.display().to_string())
        .replace("{{synced_at}}", &state.synced_at)
        .replace("{{read_only_note}}", &match config.sandbox.enabled {
            true => format!("The workspace sandbox makes them read-only to you, and blocks git writes and the network.{}", openings_note(config)),
            false => "Never edit them or run git writes in them; the permission rules and the guard hook refuse both. (The workspace sandbox is off for this project.)".to_owned(),
        })
        .replace("{{tracker_note}}", &tracker_note(config))
        .replace("{{repos_table}}", repos.trim_end())
        .replace("{{layers_table}}", layers.trim_end())
}

/// What the project opens in the sandbox (`sandbox.allowedDomains` and `excludedCommands`), so the
/// agent knows it may use them. Empty when it opens nothing.
fn openings_note(config: &WorkflowConfig) -> String {
    let list = |items: Vec<String>| items.iter().map(|item| format!("`{item}`")).collect::<Vec<_>>().join(", ");
    let domains = list(config.sandbox.allowed_domains.iter().map(ToString::to_string).collect());
    let commands = list(config.sandbox.excluded_commands.iter().map(ToString::to_string).collect());
    let mut note = String::new();
    if !domains.is_empty() {
        note.push_str(&format!(" Your shell may also reach {domains}."));
    }
    if !commands.is_empty() {
        note.push_str(&format!(" These run outside it once the engineer approves, only alone and exactly as written: {commands}."));
    }
    note
}

/// One line on the project's tracker and how to reach it.
fn tracker_note(config: &WorkflowConfig) -> String {
    match crate::tracker::active(config) {
        Some(tracker) => format!(
            "{} (keys look like `{}`). Read and update it only through `aiwf issue`, as `.aiwf/reference/tracker.md` says; every write needs the engineer's approval.",
            tracker.name(),
            tracker.keys().example()
        ),
        None => "None is connected: take ticket text from the engineer, use `DRAFT-n` keys until a ticket exists, and end with the tracker to-do in `.aiwf/reference/tracker.md`.".to_owned(),
    }
}

/// Writes `AGENTS.md`, `CLAUDE.md` and `GEMINI.md` at the workspace root.
pub fn write_workspace_doc(config: &WorkflowConfig, workspace: &Path, docs: &Path, state: &WorkspaceState) -> Result<()> {
    let rendered = render_workspace_doc(config, workspace, docs, state);
    for filename in WORKSPACE_DOCS {
        let path = workspace.join(filename);
        std::fs::write(&path, &rendered).with_context(|| format!("can't write {}", path.display()))?;
    }
    Ok(())
}

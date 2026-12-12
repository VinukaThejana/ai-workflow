//! The `CLAUDE.md` `aiwf sync` writes at the workspace root: what the repos are, where work goes,
//! and how to read code with the per-repo CodeGraph indexes.

use crate::schema::WorkflowConfig;
use crate::sync::WorkspaceState;
use anyhow::{Context, Result};
use std::path::Path;

/// The generated file. Personal notes belong in `CLAUDE.local.md`, which sync never touches.
pub const WORKSPACE_DOC: &str = "CLAUDE.md";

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

    let mut layers = String::from("| Layer | Repos | Contract | Jira title |\n|---|---|---|---|\n");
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

    TEMPLATE
        .replace("{{project}}", &config.project)
        .replace("{{docs}}", &docs.display().to_string())
        .replace("{{workspace}}", &workspace.display().to_string())
        .replace("{{synced_at}}", &state.synced_at)
        .replace("{{read_only_note}}", match config.sandbox.enabled {
            true => "The workspace sandbox makes them read-only to you, and blocks git writes and the network.",
            false => "Never edit them or run git writes in them; the permission rules and the guard hook refuse both. (The workspace sandbox is off for this project.)",
        })
        .replace("{{repos_table}}", repos.trim_end())
        .replace("{{layers_table}}", layers.trim_end())
}

/// Writes the workspace `CLAUDE.md`.
pub fn write_workspace_doc(config: &WorkflowConfig, workspace: &Path, docs: &Path, state: &WorkspaceState) -> Result<()> {
    let path = workspace.join(WORKSPACE_DOC);
    std::fs::write(&path, render_workspace_doc(config, workspace, docs, state))
        .with_context(|| format!("can't write {}", path.display()))
}

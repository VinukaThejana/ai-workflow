//! The Claude Code skills `aiwf sync` installs into an agent workspace.
//!
//! Skills are compiled into the binary from `ai-workflow/skills/`, so the binary is all a person
//! needs, and the skills always match the binary's version. They're written to
//! `<workspace>/.claude/skills/`, where Claude Code loads them only for sessions started in
//! that workspace.

use crate::schema::{Slug, WorkflowConfig};
use anyhow::{Context, Result};
use std::collections::BTreeSet;
use std::path::Path;

/// Where workspace skills live.
pub const SKILLS_DIR: &str = ".claude/skills";
/// The skills the last sync installed, so later syncs can remove ones dropped from the binary.
pub const MANIFEST_FILE: &str = ".aiwf/skills.json";

/// One skill: its folder name and its files, as `(path inside the folder, contents)`.
pub struct Skill {
    pub name: &'static str,
    pub files: &'static [(&'static str, &'static str)],
}

/// Embeds `skills/<name>/<file>` from the repo, keyed by its path inside the skill folder.
macro_rules! skill_file {
    ($skill:literal, $file:literal) => {
        ($file, include_str!(concat!("../../skills/", $skill, "/", $file)))
    };
}

/// Every skill shipped with this binary.
pub const SKILLS: &[Skill] = &[
    Skill { name: "workspace-sync", files: &[skill_file!("workspace-sync", "SKILL.md")] },
    Skill { name: "ask", files: &[skill_file!("ask", "SKILL.md")] },
    Skill {
        name: "prd",
        files: &[skill_file!("prd", "SKILL.md"), skill_file!("prd", "template.md"), skill_file!("prd", "review.md")],
    },
    Skill {
        name: "spec",
        files: &[skill_file!("spec", "SKILL.md"), skill_file!("spec", "template.md"), skill_file!("spec", "review.md")],
    },
    Skill {
        name: "bug-spec",
        files: &[skill_file!("bug-spec", "SKILL.md"), skill_file!("bug-spec", "template.md"), skill_file!("bug-spec", "review.md")],
    },
    Skill {
        name: "tickets",
        files: &[skill_file!("tickets", "SKILL.md"), skill_file!("tickets", "template.md"), skill_file!("tickets", "review.md")],
    },
    Skill { name: "amend", files: &[skill_file!("amend", "SKILL.md"), skill_file!("amend", "review.md")] },
];

/// Where shared reference lives in the workspace: material several skills point at, kept in one
/// place. Wholly owned by sync and rewritten on every run.
pub const REFERENCE_DIR: &str = ".aiwf/reference";

/// Shared reference files, as `(file name, contents)`.
pub const REFERENCE: &[(&str, &str)] = &[
    ("documents.md", include_str!("../../skills/_reference/documents.md")),
    ("question-rounds.md", include_str!("../../skills/_reference/question-rounds.md")),
    ("fresh-review.md", include_str!("../../skills/_reference/fresh-review.md")),
    ("jira.md", include_str!("../../skills/_reference/jira.md")),
    ("branches.md", include_str!("../../skills/_reference/branches.md")),
];

/// Where Claude Code project agents live.
pub const AGENTS_DIR: &str = ".claude/agents";

/// Agents installed into the workspace, as `(file name, contents)`. Rewritten on every sync.
pub const AGENTS: &[(&str, &str)] = &[("fresh-reviewer.md", include_str!("../../skills/_agents/fresh-reviewer.md"))];

/// The `jira.md` installed instead when a project has `jira.enabled: false`.
pub const JIRA_OFF: &str = include_str!("../../skills/_reference/jira-off.md");

/// The placeholders skill files may use. Anything else in `{{…}}` is a bug (a test checks).
pub const PLACEHOLDERS: &[&str] = &["{{project}}", "{{docs}}", "{{workspace}}", "{{base_branch}}", "{{clarification_status}}", "{{sync_step}}"];

/// Values substituted into skill files.
pub struct SkillContext<'a> {
    pub project: &'a str,
    pub docs: &'a Path,
    pub workspace: &'a Path,
    /// The docs repo's base branch (`docs.baseBranch`).
    pub base_branch: &'a str,
    /// The Jira status for "waiting on answers" (`jira.clarificationStatus`).
    pub clarification_status: &'a str,
    /// Whether the workspace sandbox is on (`sandbox.enabled`). It decides who runs `aiwf sync`.
    pub sandboxed: bool,
}

/// `{{sync_step}}` with the sandbox on: `aiwf docs sync` is in `sandbox.excludedCommands` and
/// auto-approved by the guard, so the agent runs it directly without interrupting the engineer.
/// Falls back to `! aiwf sync` only if an org's managed settings ignore workspace exclusions.
const SYNC_BY_ENGINEER: &str = "Run `aiwf docs sync` yourself with Bash (alone, with nothing chained to it; it refreshes both the code clones and the docs repo's remote branches):\n\n   ```\n   aiwf docs sync {{workspace}}/.aiwf/guard.json\n   ```\n\n   If an org-level sandbox policy blocks it, ask the engineer to run `! aiwf sync \"{{docs}}\"` instead and wait for its output.";

/// `{{sync_step}}` with the sandbox off: the agent runs `aiwf docs sync` directly with Bash.
const SYNC_BY_AGENT: &str = "Run `aiwf docs sync` yourself with Bash (it refreshes both the code clones and the docs repo's remote branches):\n\n   ```\n   aiwf docs sync {{workspace}}/.aiwf/guard.json\n   ```";

impl SkillContext<'_> {
    /// `template` with every placeholder filled in.
    pub fn render(&self, template: &str) -> String {
        let sync_step = if self.sandboxed { SYNC_BY_ENGINEER } else { SYNC_BY_AGENT };
        template
            .replace("{{sync_step}}", sync_step)
            .replace("{{project}}", self.project)
            .replace("{{docs}}", &self.docs.display().to_string())
            .replace("{{workspace}}", &self.workspace.display().to_string())
            .replace("{{base_branch}}", self.base_branch)
            .replace("{{clarification_status}}", self.clarification_status)
    }
}

/// Writes `skills` into the workspace, replacing earlier copies, and removes skills a previous
/// sync installed that are no longer shipped. Skills a person added by hand are left alone.
pub fn install_skills(workspace: &Path, skills: &[Skill], context: &SkillContext<'_>) -> Result<()> {
    let skills_dir = workspace.join(SKILLS_DIR);
    let manifest = workspace.join(MANIFEST_FILE);

    let previous: BTreeSet<String> = std::fs::read_to_string(&manifest)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    let current: BTreeSet<String> = skills.iter().map(|skill| skill.name.to_owned()).collect();

    // Only names that are valid skill ids are ever removed, so an edited manifest can't point
    // outside the skills folder (e.g. "../..").
    for stale in previous.difference(&current).filter(|name| Slug::try_from(name.to_string()).is_ok()) {
        let dir = skills_dir.join(stale);
        if dir.is_dir() {
            std::fs::remove_dir_all(&dir).with_context(|| format!("can't remove stale skill {}", dir.display()))?;
        }
    }

    for skill in skills {
        for (file, template) in skill.files {
            let path = skills_dir.join(skill.name).join(file);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).with_context(|| format!("can't create {}", parent.display()))?;
            }
            std::fs::write(&path, context.render(template)).with_context(|| format!("can't write {}", path.display()))?;
        }
    }

    if let Some(parent) = manifest.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&manifest, format!("{}\n", serde_json::to_string_pretty(&current)?))
        .with_context(|| format!("can't write {}", manifest.display()))
}

/// Replaces `<workspace>/.aiwf/reference/` with `files`, rendered.
pub fn install_reference(workspace: &Path, files: &[(&str, &str)], context: &SkillContext<'_>) -> Result<()> {
    let dir = workspace.join(REFERENCE_DIR);
    if dir.is_dir() {
        std::fs::remove_dir_all(&dir).with_context(|| format!("can't clear {}", dir.display()))?;
    }
    std::fs::create_dir_all(&dir).with_context(|| format!("can't create {}", dir.display()))?;
    for (name, template) in files {
        let path = dir.join(name);
        std::fs::write(&path, context.render(template)).with_context(|| format!("can't write {}", path.display()))?;
    }
    Ok(())
}

/// The reference set for a project: `jira.md` is the Jira-off variant when Jira is disabled.
pub fn project_reference(config: &WorkflowConfig) -> Vec<(&'static str, &'static str)> {
    REFERENCE
        .iter()
        .map(|&(name, contents)| if name == "jira.md" && !config.jira.enabled { (name, JIRA_OFF) } else { (name, contents) })
        .collect()
}

/// Writes the shipped agents into `<workspace>/.claude/agents/`.
pub fn install_agents(workspace: &Path, context: &SkillContext<'_>) -> Result<()> {
    let dir = workspace.join(AGENTS_DIR);
    std::fs::create_dir_all(&dir).with_context(|| format!("can't create {}", dir.display()))?;
    for (name, template) in AGENTS {
        let path = dir.join(name);
        std::fs::write(&path, context.render(template)).with_context(|| format!("can't write {}", path.display()))?;
    }
    Ok(())
}

/// Installs every shipped skill, agent and the shared reference for `config`'s project.
pub fn install_project_skills(config: &WorkflowConfig, workspace: &Path, docs: &Path) -> Result<()> {
    let context = SkillContext {
        project: &config.project,
        docs,
        workspace,
        base_branch: &config.docs.base_branch,
        clarification_status: &config.jira.clarification_status,
        sandboxed: config.sandbox.enabled,
    };
    install_skills(workspace, SKILLS, &context)?;
    install_agents(workspace, &context)?;
    install_reference(workspace, &project_reference(config), &context)
}

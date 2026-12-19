//! The agent skills `aiwf sync` installs into a workspace.
//!
//! Skills are compiled into the binary from `ai-workflow/skills/`, so the binary is all a person
//! needs, and the skills always match the binary's version. They're written to both
//! `<workspace>/.agents/skills/` (the cross-agent Agent Skills standard: Gemini CLI, Antigravity,
//! Codex, Cursor, OpenCode…) and `<workspace>/.claude/skills/` (Claude Code).

use crate::schema::{DocsStoreKind, Slug, WorkflowConfig};
use anyhow::{Context, Result};
use regex::Regex;
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::LazyLock;

/// Where Claude Code workspace skills live.
pub const SKILLS_DIR: &str = ".claude/skills";
/// Where cross-agent workspace skills live (Gemini CLI, Antigravity, Codex, Cursor, OpenCode…).
pub const AGENT_SKILLS_DIR: &str = ".agents/skills";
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
    ("fresh-reviewer.md", include_str!("../../skills/_agents/fresh-reviewer.md")),
    ("tracker.md", include_str!("../../skills/_reference/tracker.md")),
    ("branches.md", include_str!("../../skills/_reference/branches.md")),
];

/// Where Claude Code project agents live.
pub const AGENTS_DIR: &str = ".claude/agents";

/// Agents installed into the workspace, as `(file name, contents)`. Rewritten on every sync.
pub const AGENTS: &[(&str, &str)] = &[("fresh-reviewer.md", include_str!("../../skills/_agents/fresh-reviewer.md"))];

/// The `tracker.md` installed instead when the project has no tracker switched on.
pub const TRACKER_OFF: &str = include_str!("../../skills/_reference/tracker-off.md");

/// The placeholders skill files may use. Anything else in `{{…}}` is a bug (a test checks).
/// Besides these, `{{#git}}…{{/git}}`, `{{#local}}…{{/local}}` and `{{#remote}}…{{/remote}}`
/// (and legacy `{{#kan}}…{{/kan}}`) keep their text only for that docs store ([`store_blocks`]).
pub const PLACEHOLDERS: &[&str] = &[
    "{{project}}",
    "{{docs}}",
    "{{workspace}}",
    "{{base_branch}}",
    "{{sync_step}}",
    "{{tracker}}",
    "{{clarification_status}}",
    "{{status_word}}",
    "{{key_example}}",
    "{{tracker_setup}}",
    "{{tracker_notes}}",
    "{{docs_store}}",
    "{{docs_record}}",
    "{{docs_state_file}}",
    "{{docs_heading}}",
    "{{docs_workspace_heading}}",
    "{{docs_approve}}",
    "{{docs_change_note}}",
    "{{docs_review}}",
];

/// How the skills speak about the project's tracker, from its [`crate::tracker::TrackerBackend`].
#[derive(Debug, Clone, Copy)]
pub struct TrackerTerms<'a> {
    /// The tracker's name, e.g. "Kan"; "the issue tracker" when none is configured.
    pub name: &'a str,
    /// Where an issue waits on answers: a status, list, state or label name.
    pub clarification: &'a str,
    /// What `transition` moves an issue to: "status", "list", "state".
    pub status_word: &'a str,
    /// An example issue key, e.g. "PROJ-123".
    pub key_example: &'a str,
    /// The credentials sentence.
    pub setup: &'a str,
    /// Backend-specific usage notes; may be empty.
    pub notes: &'a str,
}

impl<'a> TrackerTerms<'a> {
    /// The terms for `config`'s tracker. A switched-off tracker still names itself and its
    /// clarification target, since the to-do list a person applies by hand uses them.
    pub fn of(config: &'a WorkflowConfig) -> Self {
        match crate::tracker::configured(config) {
            Some(tracker) => Self {
                name: tracker.name(),
                clarification: tracker.clarification(),
                status_word: tracker.status_word(),
                key_example: tracker.keys().example(),
                setup: tracker.setup(),
                notes: tracker.notes(),
            },
            None => Self {
                name: "the issue tracker",
                clarification: crate::tracker::clarification(config),
                status_word: "status",
                key_example: crate::tracker::KeyStyle::Prefixed.example(),
                setup: "",
                notes: "",
            },
        }
    }
}

/// Values substituted into skill files.
pub struct SkillContext<'a> {
    pub project: &'a str,
    pub docs: &'a Path,
    pub workspace: &'a Path,
    /// The docs repo's base branch (`docs.baseBranch`).
    pub base_branch: &'a str,
    /// The project's tracker, in the skills' words.
    pub tracker: TrackerTerms<'a>,
    /// Whether the workspace sandbox is on (`sandbox.enabled`). It decides who runs `aiwf sync`.
    pub sandboxed: bool,
    /// Where the documents live (`docs.store`). It picks the git or Kan wording.
    pub docs_store: DocsStoreKind,
}

static GIT_BLOCK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)\{\{#git\}\}\n?(.*?)\{\{/git\}\}\n?").expect("valid pattern"));
static LOCAL_BLOCK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)\{\{#local\}\}\n?(.*?)\{\{/local\}\}\n?").expect("valid pattern"));
static REMOTE_BLOCK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)\{\{#remote\}\}\n?(.*?)\{\{/remote\}\}\n?").expect("valid pattern"));
static KAN_BLOCK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)\{\{#kan\}\}\n?(.*?)\{\{/kan\}\}\n?").expect("valid pattern"));

fn docs_heading(store: DocsStoreKind) -> &'static str {
    match store {
        DocsStoreKind::Git => "Docs repo",
        DocsStoreKind::Local => "Local docs folder",
        DocsStoreKind::Kan => "Kan docs board",
        DocsStoreKind::KanDocuments => "Kan project documents",
        DocsStoreKind::Jira => "Jira docs store",
        DocsStoreKind::Confluence => "Confluence docs store",
        DocsStoreKind::Linear => "Linear docs store",
        DocsStoreKind::GitHub => "GitHub Issues docs store",
    }
}

fn docs_workspace_heading(store: DocsStoreKind) -> &'static str {
    match store {
        DocsStoreKind::Git => "Docs repo git and PRs",
        DocsStoreKind::Local => "Local docs folder",
        DocsStoreKind::Kan => "Docs on the Kan board",
        DocsStoreKind::KanDocuments => "Docs as Kan project documents",
        DocsStoreKind::Jira => "Docs in Jira",
        DocsStoreKind::Confluence => "Docs in Confluence",
        DocsStoreKind::Linear => "Docs in Linear",
        DocsStoreKind::GitHub => "Docs in GitHub Issues",
    }
}

/// How a reviewer approves a remote store's document, after "a reviewer": a label on the record,
/// or, for Kan documents, `status: approved` saved in the document itself.
fn docs_approve(store: DocsStoreKind) -> &'static str {
    match store {
        DocsStoreKind::KanDocuments => "edits the document in Kan, changes its `status: draft` to `status: approved`, and saves it",
        _ => "applies the approval label to the {{docs_record}}",
    }
}

/// How a publish records what changed, after "updated": a comment, or a Kan document revision.
fn docs_change_note(store: DocsStoreKind) -> &'static str {
    match store {
        DocsStoreKind::KanDocuments => "as a new revision (Kan shows its line-by-line diff and who saved it)",
        _ => "with a comment saying what changed",
    }
}

/// The `documents.md` bullet on where review feedback is.
fn docs_review(store: DocsStoreKind) -> &'static str {
    match store {
        DocsStoreKind::KanDocuments => {
            "**Review** happens in Kan: reviewers edit the documents directly (each save is a revision with a line-by-line diff, and `aiwf docs pull` brings their edits down) or comment on the cards that link to them. The document ids are in `{{docs}}/.aiwf/{{docs_state_file}}`; a published spec or ticket is linked from its card when the tracker is the same Kan. Ask the engineer to paste feedback left elsewhere."
        }
        _ => {
            "**Review comments** are on the {{docs_record}}s. The record ids are in `{{docs}}/.aiwf/{{docs_state_file}}`; when the project's tracker is the same platform, `aiwf issue show <key>` prints an issue with its comments. Otherwise ask the engineer to paste them."
        }
    }
}

/// `template` with the blocks for `store` (`{{#git}}`, `{{#local}}`, `{{#remote}}` / `{{#kan}}`)
/// kept and the others dropped, plus the store's wording placeholders filled in. A marker alone
/// on its line leaves no blank line behind, so text without markers, and a git project's skills,
/// render exactly as before.
pub fn store_blocks(template: &str, store: DocsStoreKind) -> String {
    let apply = |text: &str, re: &Regex, keep: bool| {
        if keep { re.replace_all(text, "$1").into_owned() } else { re.replace_all(text, "").into_owned() }
    };
    let text = apply(template, &GIT_BLOCK, store == DocsStoreKind::Git);
    let text = apply(&text, &LOCAL_BLOCK, store == DocsStoreKind::Local);
    let text = apply(&text, &REMOTE_BLOCK, store.is_remote());
    let text = apply(&text, &KAN_BLOCK, store.is_remote());
    let state_file = if store.is_remote() { format!("{}-docs-state.json", store.id()) } else { String::new() };
    // The wording placeholders go first: they hold the plain ones.
    text.replace("{{docs_approve}}", docs_approve(store))
        .replace("{{docs_change_note}}", docs_change_note(store))
        .replace("{{docs_review}}", docs_review(store))
        .replace("{{docs_store}}", store.label())
        .replace("{{docs_record}}", store.record_word())
        .replace("{{docs_state_file}}", &state_file)
        .replace("{{docs_heading}}", docs_heading(store))
        .replace("{{docs_workspace_heading}}", docs_workspace_heading(store))
}

/// `{{sync_step}}` with the sandbox on: `aiwf docs sync` is in `sandbox.excludedCommands` and
/// auto-approved by the guard, so the agent runs it directly without interrupting the engineer.
/// Falls back to running `aiwf sync` outside the sandbox only if an org policy blocks it.
const SYNC_BY_ENGINEER: &str = "Run `aiwf docs sync` yourself with your shell tool (alone, with nothing chained to it; it refreshes {{#git}}both the code clones and the docs repo's remote branches{{/git}}{{#local}}the read-only code clones{{/local}}{{#remote}}both the code clones and the documents from {{docs_store}}{{/remote}}):\n\n   ```\n   aiwf docs sync {{workspace}}/.aiwf/guard.json\n   ```\n\n   If an org-level sandbox policy blocks it, ask the engineer to run `aiwf sync \"{{docs}}\"` outside the sandbox (e.g. `! aiwf sync \"{{docs}}\"` in Claude Code, or in their terminal) and wait for its output.";

/// `{{sync_step}}` with the sandbox off: the agent runs `aiwf docs sync` directly.
const SYNC_BY_AGENT: &str = "Run `aiwf docs sync` yourself with your shell tool (it refreshes {{#git}}both the code clones and the docs repo's remote branches{{/git}}{{#local}}the read-only code clones{{/local}}{{#remote}}both the code clones and the documents from {{docs_store}}{{/remote}}):\n\n   ```\n   aiwf docs sync {{workspace}}/.aiwf/guard.json\n   ```";

impl SkillContext<'_> {
    /// `template` with every placeholder filled in.
    pub fn render(&self, template: &str) -> String {
        let sync_step = if self.sandboxed { SYNC_BY_ENGINEER } else { SYNC_BY_AGENT };
        store_blocks(&template.replace("{{sync_step}}", sync_step), self.docs_store)
            .replace("{{project}}", self.project)
            .replace("{{docs}}", &self.docs.display().to_string())
            .replace("{{workspace}}", &self.workspace.display().to_string())
            .replace("{{base_branch}}", self.base_branch)
            .replace("{{tracker_setup}}", self.tracker.setup)
            .replace("{{tracker_notes}}", self.tracker.notes)
            .replace("{{tracker}}", self.tracker.name)
            .replace("{{clarification_status}}", self.tracker.clarification)
            .replace("{{status_word}}", self.tracker.status_word)
            .replace("{{key_example}}", self.tracker.key_example)
    }
}

/// Strips Claude Code–only frontmatter lines (`disable-model-invocation:`) when installing into
/// `.agents/skills/` so other agents (Gemini CLI, Antigravity, Codex, Cursor…) can activate skills
/// by slash command or natural language without unknown frontmatter directives.
fn portable_skill(rendered: &str) -> String {
    let Some(rest) = rendered.strip_prefix("---\n") else { return rendered.to_owned() };
    let Some((front, body)) = rest.split_once("\n---\n") else { return rendered.to_owned() };
    let filtered: Vec<&str> = front
        .lines()
        .filter(|line| !line.trim_start().starts_with("disable-model-invocation:"))
        .collect();
    format!("---\n{}\n---\n{body}", filtered.join("\n"))
}

/// Writes `skills` into both `.claude/skills/` and `.agents/skills/`, replacing earlier copies,
/// and removes skills a previous sync installed that are no longer shipped. Hand-added skills in
/// either folder are left alone.
pub fn install_skills(workspace: &Path, skills: &[Skill], context: &SkillContext<'_>) -> Result<()> {
    let claude_dir = workspace.join(SKILLS_DIR);
    let agents_dir = workspace.join(AGENT_SKILLS_DIR);
    let manifest = workspace.join(MANIFEST_FILE);

    let previous: BTreeSet<String> = std::fs::read_to_string(&manifest)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    let current: BTreeSet<String> = skills.iter().map(|skill| skill.name.to_owned()).collect();

    // Only names that are valid skill ids are ever removed, so an edited manifest can't point
    // outside the skills folder (e.g. "../..").
    for stale in previous.difference(&current).filter(|name| Slug::try_from(name.to_string()).is_ok()) {
        for base in [&claude_dir, &agents_dir] {
            let dir = base.join(stale);
            if dir.is_dir() {
                std::fs::remove_dir_all(&dir).with_context(|| format!("can't remove stale skill {}", dir.display()))?;
            }
        }
    }

    for skill in skills {
        for (file, template) in skill.files {
            let rendered = context.render(template);
            let claude_path = claude_dir.join(skill.name).join(file);
            if let Some(parent) = claude_path.parent() {
                std::fs::create_dir_all(parent).with_context(|| format!("can't create {}", parent.display()))?;
            }
            std::fs::write(&claude_path, &rendered).with_context(|| format!("can't write {}", claude_path.display()))?;

            let agents_path = agents_dir.join(skill.name).join(file);
            if let Some(parent) = agents_path.parent() {
                std::fs::create_dir_all(parent).with_context(|| format!("can't create {}", parent.display()))?;
            }
            let portable = if *file == "SKILL.md" { portable_skill(&rendered) } else { rendered };
            std::fs::write(&agents_path, portable).with_context(|| format!("can't write {}", agents_path.display()))?;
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

/// The reference set for a project: `tracker.md` is the offline variant when no tracker is on.
pub fn project_reference(config: &WorkflowConfig) -> Vec<(&'static str, &'static str)> {
    let off = crate::tracker::active(config).is_none();
    REFERENCE
        .iter()
        .map(|&(name, contents)| if name == "tracker.md" && off { (name, TRACKER_OFF) } else { (name, contents) })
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
        base_branch: config.docs.base_branch().map_or("", |branch| branch),
        tracker: TrackerTerms::of(config),
        sandboxed: config.sandbox.enabled,
        docs_store: config.docs.store(),
    };
    install_skills(workspace, SKILLS, &context)?;
    install_agents(workspace, &context)?;
    install_reference(workspace, &project_reference(config), &context)
}

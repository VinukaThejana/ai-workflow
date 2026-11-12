//! `aiwf`: tooling for Pandyt's requirement → PRD → spec → ticket workflow.
//!
//! Each subcommand is backed by a module here:
//! - `aiwf init [specs-repo]`: [`init`], a new project's `workflow.yaml` from the template
//! - `aiwf validate <specs-repo>`: [`validate`]
//! - `aiwf sync <specs-repo>`: [`sync`], [`settings`] and [`skills`]
//! - `aiwf guard <policy>`: [`guard`], run by Claude Code as a PreToolUse hook
//! - `aiwf doctor [specs-repo]`: [`doctor`]
//! - `aiwf citations [files]`: [`citations`], cited `repo/path:line` exist in the clones
//! - `aiwf hash prd|spec …`: [`hashes`], the content hashes specs and tickets pin
//! - `aiwf drift <spec>`: [`drift`], what moved in the pinned repos since a spec was written
//! - `aiwf jira …`: [`jira`], the Jira reads and writes the skills run

pub mod body;
pub mod citations;
pub mod config;
pub mod doctor;
pub mod drift;
pub mod frontmatter;
pub(crate) mod gates;
pub mod init;
pub mod git;
pub mod hashes;
pub mod guard;
pub mod issues;
pub mod jira;
pub mod paths;
pub mod schema;
pub mod settings;
pub mod skills;
pub mod sync;
pub mod validate;
pub mod workspace_doc;

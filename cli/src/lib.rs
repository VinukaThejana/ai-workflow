//! `aiwf`: tooling for Pandyt's requirement → PRD → spec → ticket workflow.
//!
//! Each subcommand is backed by a module here:
//! - `aiwf init [docs-repo] | --user`: [`init`], the docs repo scaffold, or the personal config
//! - `aiwf update`: [`release`], installs the newest release
//! - `aiwf validate <docs-repo>`: [`validate`]
//! - `aiwf sync <docs-repo>`: [`sync`], [`settings`] and [`skills`]
//! - `aiwf guard <policy>`: [`guard`], run by Claude Code as a PreToolUse hook
//! - `aiwf docs <sync|fetch|pull|push|publish|pr|pr-view> <policy>`: [`docs`] (git) and
//!   [`docs_store`] (Kan cards or documents, Jira, Confluence, Linear, GitHub Issues), workspace
//!   sync and the docs store's remote commands
//! - `aiwf repo add …`: [`repo`], safely adds a repo to `aiwf.yaml` and syncs the workspace
//! - `aiwf cloud <install|start|guard>`: [`cloud`], the same workspace in a Claude Code cloud session
//! - `aiwf doctor [docs-repo]`: [`doctor`]
//! - `aiwf citations [files]`: [`citations`], cited `repo/path:line` exist in the clones
//! - `aiwf hash prd|spec …`: [`hashes`], the content hashes specs and tickets pin
//! - `aiwf drift <spec>`: [`drift`], what moved in the pinned repos since a spec was written
//! - `aiwf issue …` (alias `aiwf jira`): [`tracker`], the issue tracker reads and writes the skills
//!   run, against Jira, Kan, Linear or GitHub Issues

pub mod body;
pub mod citations;
pub mod cloud;
pub mod config;
pub mod deny;
pub mod docs;
pub mod docs_push;
pub mod docs_store;
pub mod doctor;
pub mod drift;
pub mod frontmatter;
pub(crate) mod gates;
pub mod init;
pub mod git;
pub mod hashes;
pub mod guard;
pub mod issues;
pub mod paths;
pub mod release;
pub mod repo;
pub mod schema;
pub mod settings;
pub mod skills;
pub mod sync;
pub mod tracker;
pub mod validate;
pub mod workspace_doc;

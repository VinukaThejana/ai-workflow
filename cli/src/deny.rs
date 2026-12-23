//! The `deny` list of `aiwf.yaml`: files the agent must never read, and `!` exceptions to them.
//!
//! Patterns work like `.gitignore` lines, relative to the workspace: one without a folder
//! (`*.pem`) matches at any depth, `*` never crosses a `/`, matching a folder covers everything
//! in it, and the last matching line wins. Unlike git, an exception can reopen a file inside a
//! blocked folder. The guard and the workspace settings both read the list through [`DenyRules`],
//! so they block the same files.

use globset::{GlobBuilder, GlobMatcher};
use serde::Deserialize;
use std::collections::BTreeSet;
use std::fmt;
use std::path::{Path, PathBuf};

/// One line of `deny`, e.g. `**/.env*` or the exception `!**/.env.example`. An unusable pattern
/// is an error on load, so a typo can't silently leave a secret readable.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct DenyPattern(String);

impl DenyPattern {
    fn is_exception(&self) -> bool {
        self.0.starts_with('!')
    }
}

impl TryFrom<String> for DenyPattern {
    type Error = String;
    fn try_from(pattern: String) -> Result<Self, String> {
        Rule::parse(&pattern).map(|_| Self(pattern))
    }
}

impl fmt::Display for DenyPattern {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

struct Rule {
    /// The pattern relative to the workspace, without its `!`.
    glob: String,
    matcher: GlobMatcher,
    exception: bool,
}

impl Rule {
    fn parse(pattern: &str) -> Result<Self, String> {
        let (exception, body) = pattern.strip_prefix('!').map_or((false, pattern), |rest| (true, rest));
        let body = body.trim_end_matches('/');
        if body.trim().is_empty() || ["~", "./", "../"].iter().any(|prefix| body.starts_with(prefix)) {
            return Err(format!("must be a glob inside the workspace like '**/.env*' or '!**/.env.example' (was {pattern:?})"));
        }
        let glob = if body.contains('/') { body.trim_start_matches('/').to_owned() } else { format!("**/{body}") };
        let matcher = GlobBuilder::new(&glob)
            .literal_separator(true)
            .build()
            .map_err(|error| format!("isn't a valid glob: {error}"))?
            .compile_matcher();
        Ok(Self { glob, matcher, exception })
    }

    /// Whether the pattern matches `path` or a folder it's in.
    fn matches(&self, path: &Path) -> bool {
        path.ancestors().any(|path| self.matcher.is_match(path))
    }
}

/// A compiled `deny` list.
pub struct DenyRules(Vec<Rule>);

impl DenyRules {
    /// Compiles `patterns`, which were validated as [`DenyPattern`]s when `aiwf.yaml` was loaded.
    pub fn new(patterns: &[String]) -> Self {
        Self(patterns.iter().filter_map(|pattern| Rule::parse(pattern).ok()).collect())
    }

    /// Whether the agent may not read `path`, given relative to the workspace.
    pub fn blocks(&self, path: &Path) -> bool {
        self.0.iter().rev().find(|rule| rule.matches(path)).is_some_and(|rule| !rule.exception)
    }

    /// The list as gitignore patterns with no exceptions, for Claude Code's `Read` deny rules,
    /// where a `!` rule can't undo an absolute one. A pattern stays as written unless one of the
    /// clones' `files` is an exception to it; then it becomes the files it still blocks. Sync
    /// recomputes them each run, and only sync changes the clones.
    pub fn without_exceptions(&self, files: &[PathBuf]) -> BTreeSet<String> {
        let mut patterns = BTreeSet::new();
        for rule in self.0.iter().filter(|rule| !rule.exception) {
            let (blocked, excepted): (Vec<_>, Vec<_>) =
                files.iter().filter(|file| rule.matches(file)).partition(|file| self.blocks(file));
            if excepted.is_empty() {
                patterns.insert(rule.glob.clone());
            } else {
                patterns.extend(blocked.into_iter().map(|file| escape(file)));
            }
        }
        patterns
    }
}

/// `path` as a gitignore pattern matching only itself.
fn escape(path: &Path) -> String {
    let mut escaped = String::new();
    for char in path.display().to_string().chars() {
        if matches!(char, '*' | '?' | '[' | '\\') {
            escaped.push('\\');
        }
        escaped.push(char);
    }
    escaped
}

/// Exceptions with no blocking pattern before them, which therefore do nothing.
pub fn idle_exceptions(patterns: &[DenyPattern]) -> &[DenyPattern] {
    let first_block = patterns.iter().position(|pattern| !pattern.is_exception()).unwrap_or(patterns.len());
    &patterns[..first_block]
}

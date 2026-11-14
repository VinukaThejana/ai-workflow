//! `aiwf citations`: checks that every `repo/path[:line]` a document cites exists in the
//! workspace clones, with the line inside the file. A citation followed by `(origin/<branch>
//! [commit])` is checked on that branch or commit instead of the checkout. It's deterministic, so it catches made-up or
//! mistyped evidence the fresh reviewer (the same kind of model as the author) may share.
//!
//! A document whose header has `mappedAt: { <repo>: <commit> }` (ARCHITECTURE.md does) also gets a
//! warning for each cited file that changed in its repo since that commit, so stale map entries
//! surface on their own.

use crate::config::workspace_path;
use crate::frontmatter::split;
use crate::git::git;
use crate::issues::Issue;
use crate::schema::{UserConfig, WorkflowConfig};
use regex::Regex;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// `repo/path/file.ext`, optionally `:line` or `:from-to`, optionally followed by the branch it
/// was read on: `(origin/uat)` or `(origin/uat 3f2c1ab)`. Without one, it's the base branch.
static CITATION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"([A-Za-z0-9][A-Za-z0-9_.-]*)/([A-Za-z0-9_./-]*[A-Za-z0-9_-]\.[A-Za-z0-9]+)(?::(\d+)(?:-(\d+))?)?(?:\s*\((origin/[A-Za-z0-9_./-]+)(?:\s+([0-9a-f]{7,40}))?\))?").expect("valid pattern")
});

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Mapped {
    #[serde(default)]
    mapped_at: BTreeMap<String, String>,
}

/// The documents checked when none are named: the architecture map and every evidence note and spec.
pub fn default_documents(docs_root: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut add = |path: PathBuf| {
        if path.is_file() {
            found.push(path);
        }
    };
    add(docs_root.join("ARCHITECTURE.md"));
    for entry in std::fs::read_dir(docs_root.join("architecture")).into_iter().flatten().flatten() {
        if entry.path().extension().is_some_and(|ext| ext == "md") {
            add(entry.path());
        }
    }
    for area in std::fs::read_dir(docs_root.join("prds")).into_iter().flatten().flatten() {
        for entry in std::fs::read_dir(area.path().join("inputs")).into_iter().flatten().flatten() {
            if entry.file_name().to_string_lossy().ends_with("-evidence.md") {
                add(entry.path());
            }
        }
    }
    for spec in std::fs::read_dir(docs_root.join("specs")).into_iter().flatten().flatten() {
        add(spec.path().join("spec.md"));
        for entry in std::fs::read_dir(spec.path().join("notes")).into_iter().flatten().flatten() {
            add(entry.path());
        }
    }
    found.sort();
    found
}

/// Checks every citation of a configured repo in `documents`.
pub fn check_citations(config: &WorkflowConfig, user: &UserConfig, docs_root: &Path, documents: &[PathBuf]) -> Vec<Issue> {
    let workspace = workspace_path(config, user);
    let repos: BTreeSet<&str> = config.repos.iter().map(|repo| &*repo.name).collect();
    let mut issues = Vec::new();

    for document in documents {
        let label = document.strip_prefix(docs_root).unwrap_or(document).display().to_string();
        let Ok(text) = std::fs::read_to_string(document) else {
            issues.push(Issue::error(&label, "can't be read"));
            continue;
        };
        let mapped = split(&text)
            .ok()
            .and_then(|(header, _)| serde_norway::from_str::<Mapped>(header).ok())
            .map(|mapped| mapped.mapped_at)
            .unwrap_or_default();
        let mut changed_reported: BTreeSet<String> = BTreeSet::new();

        for captures in CITATION.captures_iter(&text) {
            let repo = &captures[1];
            if !repos.contains(repo) {
                continue;
            }
            let path = &captures[2];
            let cited = &captures[0];
            let clone = workspace.join(repo);
            // A branch citation is read from git at its commit (or the branch tip), never the checkout.
            let revision = captures.get(6).or(captures.get(5)).map(|m| m.as_str());
            let contents = match revision {
                Some(revision) => {
                    let shown = git(&["show", &format!("{revision}:{path}")], Some(&clone));
                    shown.ok.then_some(shown.out)
                }
                None => std::fs::read_to_string(clone.join(path)).ok(),
            };
            let Some(contents) = contents else {
                let place = revision.map_or("the workspace clone".to_owned(), |revision| format!("{revision} (sync, then check the branch and commit)"));
                issues.push(Issue::error(&label, format!("cites {cited}, but {repo}/{path} doesn't exist in {place}")));
                continue;
            };
            let length = contents.lines().count();
            let last = captures.get(4).or(captures.get(3)).and_then(|m| m.as_str().parse::<usize>().ok());
            if let Some(line) = last
                && (line == 0 || line > length)
            {
                issues.push(Issue::error(&label, format!("cites {cited}, but {repo}/{path} has {length} lines")));
            }
            if let Some(pin) = mapped.get(repo)
                && revision.is_none()
                && changed_reported.insert(format!("{repo}/{path}"))
            {
                let diff = git(&["diff", "--name-only", "--no-renames", &format!("{pin}..HEAD"), "--", path], Some(&workspace.join(repo)));
                if diff.ok && !diff.out.is_empty() {
                    issues.push(Issue::warning(&label, format!("{repo}/{path} changed since it was mapped at {pin}; check what this document says about it")));
                }
            }
        }
    }
    issues
}

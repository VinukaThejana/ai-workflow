//! `aiwf drift`: how far each repo a spec pinned has moved in the workspace since the spec was
//! written, and whether the files the spec cites changed. `/tickets` runs it before writing tickets.

use crate::config::workspace_path;
use crate::frontmatter::{parse_yaml, split};
use crate::git::git;
use crate::schema::{SpecHeader, UserConfig, WorkflowConfig};
use anyhow::{Context, Result, bail};
use regex::Regex;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// `repo/path/file.ext`, optionally followed by `:line`, as cited in specs and evidence notes.
static CITATION: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"([A-Za-z0-9][A-Za-z0-9_.-]*)/([A-Za-z0-9_./-]*[A-Za-z0-9_-]\.[A-Za-z0-9]+)").expect("valid pattern"));

/// Where one pinned repo stands now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Drift {
    /// The clone is still at the pinned commit.
    Unchanged,
    /// The clone has moved on. `cited` lists changed files the spec cites, and `others` counts the rest.
    Moved { commits: usize, cited: Vec<String>, others: usize },
    /// The clone is on a different branch from the one pinned.
    OtherBranch { now: String },
    /// The clone isn't a descendant of the pin: it's behind it, or has diverged from it.
    /// Sync the workspace (or check the pin) before trusting the comparison.
    NotAhead,
    /// The clone or the pinned commit can't be found.
    Unknown { reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoDrift {
    pub repo: String,
    pub pinned: String,
    pub drift: Drift,
}

/// The spec folder for `key_or_folder`: either `specs/<folder>` itself or the one starting `<KEY>-`.
pub fn find_spec(specs_root: &Path, key_or_folder: &str) -> Result<PathBuf> {
    let specs = specs_root.join("specs");
    let direct = specs.join(key_or_folder);
    if direct.join("spec.md").is_file() {
        return Ok(direct);
    }
    let prefix = format!("{key_or_folder}-");
    let matches: Vec<PathBuf> = std::fs::read_dir(&specs)
        .with_context(|| format!("no specs folder at {}", specs.display()))?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.join("spec.md").is_file())
        .filter(|path| path.file_name().and_then(|name| name.to_str()).is_some_and(|name| name.starts_with(&prefix)))
        .collect();
    match matches.as_slice() {
        [only] => Ok(only.clone()),
        [] => bail!("no spec for '{key_or_folder}' under {}", specs.display()),
        _ => bail!("more than one spec folder starts with '{prefix}'; pass the folder name"),
    }
}

/// Paths the spec (and its `notes/`) cites in `repo`, relative to that repo.
pub fn cited_files(spec_folder: &Path, repo: &str) -> BTreeSet<String> {
    let mut texts = vec![std::fs::read_to_string(spec_folder.join("spec.md")).unwrap_or_default()];
    if let Ok(notes) = std::fs::read_dir(spec_folder.join("notes")) {
        texts.extend(notes.flatten().filter_map(|entry| std::fs::read_to_string(entry.path()).ok()));
    }
    texts
        .iter()
        .flat_map(|text| CITATION.captures_iter(text).filter(|c| &c[1] == repo).map(|c| c[2].to_owned()).collect::<Vec<_>>())
        .collect()
}

/// Compares every repo the spec pins with its workspace clone.
pub fn spec_drift(config: &WorkflowConfig, user: &UserConfig, spec_folder: &Path) -> Result<Vec<RepoDrift>> {
    let text = std::fs::read_to_string(spec_folder.join("spec.md"))?;
    let (header, _) = split(&text).map_err(anyhow::Error::msg)?;
    let spec: SpecHeader = parse_yaml(header).map_err(anyhow::Error::msg)?;
    let workspace = workspace_path(config, user);

    Ok(spec
        .repos
        .iter()
        .map(|(repo, pin)| {
            let dir = workspace.join(repo);
            let run = |args: &[&str]| git(args, Some(&dir));
            let pinned = pin.commit.to_string();
            let drift = if !dir.join(".git").exists() {
                Drift::Unknown { reason: format!("no clone at {}; run aiwf sync", dir.display()) }
            } else if !run(&["cat-file", "-e", &format!("{pinned}^{{commit}}")]).ok {
                Drift::Unknown { reason: format!("pinned commit {pinned} isn't in the clone") }
            } else {
                let now = run(&["branch", "--show-current"]).out;
                if now != *pin.branch {
                    Drift::OtherBranch { now }
                } else {
                    let range = format!("{pinned}..HEAD");
                    let count = run(&["rev-list", "--count", &range]);
                    // --no-renames: a cited file that moved counts as changed under its old path.
                    let diff = run(&["diff", "--name-only", "--no-renames", &range]);
                    match count.out.parse::<usize>() {
                        _ if !run(&["merge-base", "--is-ancestor", &pinned, "HEAD"]).ok => Drift::NotAhead,
                        Ok(_) if !count.ok || !diff.ok => Drift::Unknown { reason: format!("git failed comparing {range}") },
                        Ok(0) => Drift::Unchanged,
                        Ok(commits) => {
                            let changed: BTreeSet<String> = diff.out.lines().map(str::to_owned).collect();
                            let cited = cited_files(spec_folder, repo);
                            let hit: Vec<String> = changed.intersection(&cited).cloned().collect();
                            Drift::Moved { commits, others: changed.len() - hit.len(), cited: hit }
                        }
                        Err(_) => Drift::Unknown { reason: format!("git failed comparing {range}") },
                    }
                }
            };
            RepoDrift { repo: repo.clone(), pinned, drift }
        })
        .collect())
}

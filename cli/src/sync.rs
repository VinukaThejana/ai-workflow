//! `aiwf sync`: brings the agent-only workspace up to date with each repo's base branch, and
//! fetches every other branch so skills can read them (`git show origin/uat:<path>`) without
//! checking them out.

use crate::config::{user_config_path, workspace_path};
use crate::git::{first_line, git_no_hooks, remote_slug};
use crate::paths::absolute;
use crate::schema::{Repo, Sandbox, UserConfig, WorkflowConfig};
use crate::settings::{write_json, write_workspace_settings};
use crate::skills::install_project_skills;
use crate::workspace_doc::write_workspace_doc;
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::SystemTime;

/// Where the branch and commit of each synced repo are recorded. `/spec` copies its pins from it.
pub const STATE_FILE: &str = ".aiwf/state.json";
/// Held while a sync runs, so two syncs never race on the same clones.
pub const LOCK_FILE: &str = ".aiwf/sync.lock";

/// What happened to a repo that synced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Cloned,
    Updated,
    Unchanged,
}

/// The outcome for one repo: synced to its base branch, or skipped and left untouched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RepoOutcome {
    Synced {
        change: Change,
        /// The branch the clone is on: always the configured base branch.
        branch: String,
        commit: String,
        /// Something worth telling the engineer: a branch switch, or an indexing problem.
        note: Option<String>,
    },
    Skipped { reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoResult {
    pub repo: String,
    pub outcome: RepoOutcome,
}

impl RepoResult {
    /// `cloned`, `updated`, `unchanged` or `skipped`, for display.
    pub fn label(&self) -> &'static str {
        match &self.outcome {
            RepoOutcome::Synced { change: Change::Cloned, .. } => "cloned",
            RepoOutcome::Synced { change: Change::Updated, .. } => "updated",
            RepoOutcome::Synced { change: Change::Unchanged, .. } => "unchanged",
            RepoOutcome::Skipped { .. } => "skipped",
        }
    }

    pub fn change(&self) -> Option<Change> {
        match &self.outcome {
            RepoOutcome::Synced { change, .. } => Some(*change),
            RepoOutcome::Skipped { .. } => None,
        }
    }

    /// The synced commit. Skipped repos have none: their HEAD is not a trustworthy pin.
    pub fn commit(&self) -> Option<&str> {
        match &self.outcome {
            RepoOutcome::Synced { commit, .. } => Some(commit),
            RepoOutcome::Skipped { .. } => None,
        }
    }

    /// The skip reason, or a synced repo's note.
    pub fn note(&self) -> Option<&str> {
        match &self.outcome {
            RepoOutcome::Synced { note, .. } => note.as_deref(),
            RepoOutcome::Skipped { reason } => Some(reason),
        }
    }

    pub fn is_skipped(&self) -> bool {
        matches!(self.outcome, RepoOutcome::Skipped { .. })
    }
}

/// Whether a clone needs a first index or an incremental one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IndexMode {
    Init,
    Sync,
}

/// What `.aiwf/state.json` holds. Only synced repos have pins; skipped ones are listed with the
/// reason, so nothing pins a clone that's dirty, on another branch or behind its remote.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceState {
    pub project: String,
    pub synced_at: String,
    pub repos: BTreeMap<String, RepoState>,
    #[serde(default)]
    pub skipped: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoState {
    pub base_branch: String,
    pub commit: String,
}

/// Syncs every repo, indexes what needs it, and rewrites the workspace's safety settings, skills,
/// state and `CLAUDE.md`.
///
/// It only ever clones, fetches or fast-forwards. A clone with local changes, on another branch it can't
/// safely leave, with a different remote, or that can't fast-forward is skipped and left
/// untouched, so a sync can never destroy work. Remotes are cloned from `user`'s rewritten URL.
/// `indexer` returns a warning, if any.
///
/// In a cloud session (`user.cloud`) the clones are the attached repos, so their `origin` and
/// branch are the session's, and Claude Code's sandbox stays off: the VM is the boundary.
pub fn sync_workspace(
    config: &WorkflowConfig,
    user: &UserConfig,
    docs_root: &Path,
    indexer: &dyn Fn(&Path, IndexMode) -> Option<String>,
) -> Result<(PathBuf, Vec<RepoResult>)> {
    let mut config = config.clone();
    if user.cloud {
        config.sandbox = Sandbox { enabled: false, ..config.sandbox };
    }
    let config = &config;
    let workspace = workspace_path(config, user);
    std::fs::create_dir_all(workspace.join(".aiwf")).with_context(|| format!("can't create {}", workspace.display()))?;
    let _lock = SyncLock::take(&workspace)?;
    install_project_skills(config, &workspace, &absolute(docs_root))?;

    // Git work runs in parallel; indexing runs one repo at a time to keep memory flat.
    let mut results: Vec<RepoResult> = std::thread::scope(|scope| {
        let handles: Vec<_> =
            config.repos.iter().map(|repo| scope.spawn(|| sync_repo(&workspace, repo, user))).collect();
        handles.into_iter().map(|handle| handle.join().expect("sync thread panicked")).collect()
    });

    for result in &mut results {
        let dir = workspace.join(&result.repo);
        let RepoOutcome::Synced { change, note, .. } = &mut result.outcome else { continue };
        // A clone with no index gets one, even if an earlier sync failed to build it.
        let mode = if !dir.join(".codegraph").is_dir() {
            IndexMode::Init
        } else if *change == Change::Updated {
            IndexMode::Sync
        } else {
            continue;
        };
        if let Some(warning) = indexer(&dir, mode) {
            *note = Some(match note.take() {
                Some(earlier) => format!("{earlier}; {warning}"),
                None => warning,
            });
        }
    }

    // After the repos sync, so the sandbox's write denials list each clone's current entries.
    write_workspace_settings(config, &workspace, docs_root)?;
    let state = write_state(&workspace, config, &results)?;
    write_workspace_doc(config, &workspace, &absolute(docs_root), &state)?;
    Ok((workspace, results))
}

fn sync_repo(workspace: &Path, repo: &Repo, user: &UserConfig) -> RepoResult {
    let dir = workspace.join(&*repo.name);
    let url = user.resolve_remote(&repo.remote);
    let result = |outcome| RepoResult { repo: repo.name.to_string(), outcome };
    let skipped = |reason: String| result(RepoOutcome::Skipped { reason });
    let run = |args: &[&str]| git_no_hooks(args, Some(&dir));

    let mut change = Change::Unchanged;
    let mut note = None;
    if !dir.join(".git").join("HEAD").is_file() {
        if std::fs::read_dir(&dir).is_ok_and(|mut entries| entries.next().is_some()) {
            return skipped("folder exists but isn't a git clone".into());
        }
        let dir_arg = dir.display().to_string();
        let clone = git_no_hooks(&["clone", "--quiet", "--branch", &repo.base_branch, "--", &url, &dir_arg], None);
        if !clone.ok {
            let hint = if user.cloud {
                " (attach this repo to the cloud session)".to_owned()
            } else if url == *repo.remote {
                format!(" (if you reach GitHub through an SSH alias or HTTPS, add a remoteRewrites entry to {})", user_config_path().display())
            } else {
                format!(" (cloned from rewritten URL {url})")
            };
            return skipped(format!("clone failed: {}{hint}", first_line(&clone.err)));
        }
        change = Change::Cloned;
    }
    if let Err(error) = exclude_index_folder(&dir) {
        return skipped(format!("can't exclude {INDEX_FOLDER} from git: {error}"));
    }

    let head = run(&["rev-parse", "HEAD"]);
    if !head.ok {
        return skipped(format!("can't read HEAD: {}", first_line(&head.err)));
    }
    if change == Change::Unchanged {
        // Accept the canonical URL too, for people who rewrite through git's own `insteadOf`.
        let origin = run(&["config", "--get", "remote.origin.url"]).out;
        // A cloud session's origin may go through its GitHub proxy, so only the repo it names counts.
        let same_repo = || {
            let slug = |url| remote_slug(url).map(|(owner, name)| format!("{owner}/{name}").to_lowercase());
            user.cloud && slug(&origin).is_some_and(|found| Some(found) == slug(&repo.remote))
        };
        if origin != url && origin != *repo.remote && !same_repo() {
            return skipped(format!("origin is '{origin}', expected '{url}'"));
        }
        let status = run(&["status", "--porcelain"]);
        if !status.ok {
            return skipped(format!("can't read status: {}", first_line(&status.err)));
        }
        if !status.out.is_empty() {
            return skipped("has local changes".into());
        }
        if user.cloud
            && let Err(reason) = complete_clone(&dir)
        {
            return skipped(reason);
        }
        let branch = run(&["branch", "--show-current"]).out;
        if branch != *repo.base_branch {
            // A cloud session's own branch has no upstream: compare it with every remote branch.
            let pushed: &[&str] = if user.cloud { &["HEAD", "--not", "--remotes=origin"] } else { &["@{upstream}..HEAD"] };
            if let Err(reason) = follow_base_branch(&dir, &branch, &repo.base_branch, pushed) {
                return skipped(reason);
            }
            note = Some(format!("switched from '{branch}' to '{}'", repo.base_branch));
        }
        // Every branch, not just the base: skills read other branches (`origin/uat`…) without
        // checking them out. The explicit refspec works even on a single-branch clone, and
        // `--prune` drops branches deleted on the remote.
        let fetch = run(&["fetch", "--quiet", "--prune", "origin", "+refs/heads/*:refs/remotes/origin/*"]);
        if !fetch.ok {
            return skipped(format!("fetch failed: {}", first_line(&fetch.err)));
        }
        let tracking = format!("refs/remotes/origin/{}", repo.base_branch);
        if !run(&["rev-parse", "--verify", "--quiet", &tracking]).ok {
            return skipped(format!("origin has no '{}' branch", repo.base_branch));
        }
        if !run(&["merge", "--ff-only", "--quiet", &tracking]).ok {
            return skipped("can't fast-forward (local commits?)".into());
        }
    }

    let after = run(&["rev-parse", "HEAD"]);
    let branch = run(&["branch", "--show-current"]).out;
    if !after.ok || branch != *repo.base_branch {
        return skipped(format!("ended on '{branch}' at an unreadable HEAD; run sync again"));
    }
    if change == Change::Unchanged && after.out != head.out {
        change = Change::Updated;
    }
    result(RepoOutcome::Synced { change, branch, commit: after.out, note })
}

/// Moves a clean clone from `current` to the configured `base` branch after `aiwf.yaml`
/// changed it. Only switches when nothing can be lost: `current` has no commits of its own (none in
/// the `unpushed` range), and any existing local `base` has none either. Otherwise returns the
/// reason the clone is skipped instead.
fn follow_base_branch(dir: &Path, current: &str, base: &str, unpushed: &[&str]) -> std::result::Result<(), String> {
    let refused = format!("on branch '{current}', expected '{base}'");
    let run = |args: &[&str]| git_no_hooks(args, Some(dir));

    let unpushed = run(&[&["rev-list", "--count"], unpushed].concat());
    if !unpushed.ok || unpushed.out != "0" {
        return Err(refused);
    }
    let tracking = format!("refs/remotes/origin/{base}");
    if !run(&["fetch", "--quiet", "--end-of-options", "origin", &format!("+refs/heads/{base}:{tracking}")]).ok {
        return Err(format!("{refused}, and origin has no '{base}' branch"));
    }

    let switched = if run(&["rev-parse", "--verify", "--quiet", &format!("refs/heads/{base}")]).ok {
        run(&["merge-base", "--is-ancestor", base, &tracking]).ok && run(&["switch", "--quiet", base]).ok
    } else {
        run(&["switch", "--quiet", "--track", &format!("origin/{base}")]).ok
    };
    if switched { Ok(()) } else { Err(refused) }
}

/// Fetches what a cloud session's clone may lack: every branch, and the full history that pins and
/// drift checks read.
fn complete_clone(dir: &Path) -> std::result::Result<(), String> {
    let run = |args: &[&str]| git_no_hooks(args, Some(dir));
    // A single-branch clone can't track any other branch until its refspec covers them all.
    if !run(&["remote", "set-branches", "origin", "*"]).ok {
        return Err("can't track every branch of origin".to_owned());
    }
    let mut fetch = vec!["fetch", "--quiet"];
    if run(&["rev-parse", "--is-shallow-repository"]).out == "true" {
        fetch.push("--unshallow");
    }
    fetch.extend(["origin", "+refs/heads/*:refs/remotes/origin/*"]);
    let fetched = run(&fetch);
    if fetched.ok { Ok(()) } else { Err(format!("fetch failed: {}", first_line(&fetched.err))) }
}

/// CodeGraph's per-clone index folder.
const INDEX_FOLDER: &str = ".codegraph/";

/// Lists the index folder in the clone's `.git/info/exclude`, so it never counts as a local
/// change. That file is local to the clone and never committed, so no repo is modified. It's only
/// ever appended to.
fn exclude_index_folder(dir: &Path) -> std::io::Result<()> {
    let exclude = dir.join(".git").join("info").join("exclude");
    let existing = match std::fs::read(&exclude) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(error) => return Err(error),
    };
    let entry = format!("/{INDEX_FOLDER}");
    if String::from_utf8_lossy(&existing).lines().any(|line| line.trim() == entry) {
        return Ok(());
    }
    if let Some(parent) = exclude.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let separator = if existing.is_empty() || existing.ends_with(b"\n") { "" } else { "\n" };
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(&exclude)?;
    write!(file, "{separator}# added by aiwf sync\n{entry}\n")
}

fn write_state(workspace: &Path, config: &WorkflowConfig, results: &[RepoResult]) -> Result<WorkspaceState> {
    let mut repos = BTreeMap::new();
    let mut skipped = BTreeMap::new();
    for result in results {
        match &result.outcome {
            RepoOutcome::Synced { branch, commit, .. } => {
                repos.insert(result.repo.clone(), RepoState { base_branch: branch.clone(), commit: commit.clone() });
            }
            RepoOutcome::Skipped { reason } => {
                skipped.insert(result.repo.clone(), reason.clone());
            }
        }
    }
    let state = WorkspaceState {
        project: config.project.to_string(),
        synced_at: humantime::format_rfc3339_seconds(SystemTime::now()).to_string(),
        repos,
        skipped,
    };
    write_json(&workspace.join(STATE_FILE), &serde_json::to_value(&state)?)?;
    Ok(state)
}

/// Exclusive while it lives: created with `create_new`, removed on drop.
struct SyncLock(PathBuf);

impl SyncLock {
    fn take(workspace: &Path) -> Result<Self> {
        let path = workspace.join(LOCK_FILE);
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                let _ = writeln!(file, "{}", std::process::id());
                Ok(Self(path))
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => bail!(
                "another sync is running on this workspace (lock: {}). If none is, delete that file and retry",
                path.display()
            ),
            Err(error) => Err(error).with_context(|| format!("can't create {}", path.display())),
        }
    }
}

impl Drop for SyncLock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Default indexer: CodeGraph. A missing CodeGraph is a warning, not a failure.
pub fn codegraph_indexer(dir: &Path, mode: IndexMode) -> Option<String> {
    let args: &[&str] = match mode {
        IndexMode::Init => &["init", "--yes"],
        IndexMode::Sync => &["sync", "--quiet"],
    };
    match Command::new("codegraph").args(args).arg(dir).output() {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            Some("codegraph isn't installed; skipped indexing".into())
        }
        Err(error) => Some(format!("codegraph couldn't start: {error}")),
        Ok(output) if output.status.success() => None,
        Ok(output) => Some(format!("codegraph failed: {}", first_line(&String::from_utf8_lossy(&output.stderr)))),
    }
}

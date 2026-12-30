//! `aiwf docs`: git remote and GitHub PR operations on the docs repo, run for the agent.
//!
//! The agent's sandbox has no network and can't read `~/.ssh` or `~/.config/gh`, so plain
//! `git fetch`/`pull`/`push` and `gh` can't run inside it. `aiwf sync` lists these exact
//! commands (pinned to `<workspace>/.aiwf/guard.json`) in `sandbox.excludedCommands`, so only
//! these calls run outside the sandbox. They trust only inputs the agent can't write: the guard
//! policy, `aiwf.yaml`, and the docs repo's `.git/config` and `.git/hooks`, all write-locked by
//! the sandbox. Git always runs with hooks disabled (`core.hooksPath=/dev/null`).

use crate::cloud::in_cloud;
use crate::frontmatter::split;
use crate::git::{first_line, git_no_hooks, remote_slug};
use crate::guard::GuardPolicy;
use crate::settings::POLICY_FILE;
use anyhow::{Context, Result, bail};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Where the agent writes a PR title and body before calling `aiwf docs pr <policy>`.
/// Lives inside `.aiwf/` (outside the docs repo, so never committed) and stays writable by the
/// sandbox.
pub const PR_DRAFT_FILE: &str = ".aiwf/pr.md";

/// State of the docs repo's local base branch relative to `origin/<baseBranch>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BaseStatus {
    NoRemote,
    MissingRemoteBase,
    UpToDate,
    FastForwarded { commits: u64 },
    DirtyOnBase,
    Ahead(u64),
    Diverged { ahead: u64, behind: u64 },
}

/// State of a non-base branch relative to `origin/<branch>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpstreamStatus {
    Unpushed,
    UpToDate,
    Ahead(u64),
    Behind(u64),
    Diverged { ahead: u64, behind: u64 },
}

/// Snapshot of the docs repo after `fetch_docs`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocsStatus {
    pub branch: Option<String>,
    pub base_branch: String,
    pub dirty_files: Vec<String>,
    pub stashes: Vec<String>,
    pub base_status: BaseStatus,
    pub upstream: Option<UpstreamStatus>,
    /// `(ahead, behind)` of `HEAD` relative to `origin/<baseBranch>` when on a non-base branch.
    pub vs_base: Option<(u64, u64)>,
    /// True when on a non-base branch that has no commits ahead of `origin/<baseBranch>` while
    /// `origin/<baseBranch>` has moved past it (typical of an already-merged PR branch).
    pub already_merged: bool,
    /// Remote branches on `origin` other than `HEAD` and `<baseBranch>`, newest first.
    pub remote_branches: Vec<String>,
}

impl DocsStatus {
    /// Human- and agent-readable summary printed by `aiwf docs fetch` and `aiwf docs sync`.
    pub fn format(&self) -> String {
        let mut out = String::new();
        match &self.branch {
            Some(branch) => out.push_str(&format!("branch:       {branch}\n")),
            None => out.push_str("branch:       (detached HEAD)\n"),
        }
        if self.dirty_files.is_empty() {
            out.push_str("working tree: clean\n");
        } else {
            out.push_str(&format!("working tree: {} uncommitted change(s)\n", self.dirty_files.len()));
            for entry in self.dirty_files.iter().take(15) {
                out.push_str(&format!("  {entry}\n"));
            }
            if self.dirty_files.len() > 15 {
                out.push_str(&format!("  … and {} more\n", self.dirty_files.len() - 15));
            }
        }
        let base_line = match self.base_status {
            BaseStatus::NoRemote => "no origin remote configured".to_owned(),
            BaseStatus::MissingRemoteBase => format!("origin has no '{}' branch yet", self.base_branch),
            BaseStatus::UpToDate => format!("up to date with origin/{}", self.base_branch),
            BaseStatus::FastForwarded { commits: 0 } => format!("created from origin/{}", self.base_branch),
            BaseStatus::FastForwarded { commits } => {
                format!("fast-forwarded {commits} commit(s) from origin/{}", self.base_branch)
            }
            BaseStatus::DirtyOnBase => {
                format!("checked out with uncommitted changes (not fast-forwarded; origin/{} fetched)", self.base_branch)
            }
            BaseStatus::Ahead(n) => format!("ahead of origin/{} by {n} commit(s)", self.base_branch),
            BaseStatus::Diverged { ahead, behind } => {
                format!("diverged from origin/{} ({ahead} ahead, {behind} behind)", self.base_branch)
            }
        };
        out.push_str(&format!("base ({}):  {base_line}\n", self.base_branch));

        if let Some(upstream) = &self.upstream {
            let line = match upstream {
                UpstreamStatus::Unpushed => "not pushed yet".to_owned(),
                UpstreamStatus::UpToDate => "up to date with origin".to_owned(),
                UpstreamStatus::Ahead(n) => format!("ahead of origin by {n} commit(s)"),
                UpstreamStatus::Behind(n) => format!("behind origin by {n} commit(s) — run `aiwf docs pull`"),
                UpstreamStatus::Diverged { ahead, behind } => {
                    format!("diverged from origin ({ahead} ahead, {behind} behind) — merge origin branch locally")
                }
            };
            out.push_str(&format!("upstream:     {line}\n"));
        }
        if let Some((ahead, behind)) = self.vs_base {
            let line = if self.already_merged {
                format!(
                    "already merged into origin/{} ({behind} commit(s) behind, 0 ahead) — safe to switch to a fresh branch and delete with `git branch -d`",
                    self.base_branch
                )
            } else if ahead == 0 && behind == 0 {
                format!("at origin/{} (no commits yet)", self.base_branch)
            } else if behind == 0 {
                format!("{ahead} commit(s) ahead of origin/{}", self.base_branch)
            } else {
                format!(
                    "{ahead} commit(s) ahead, {behind} commit(s) behind origin/{} — merge origin/{} to catch up",
                    self.base_branch, self.base_branch
                )
            };
            out.push_str(&format!("vs base:      {line}\n"));
        }
        if !self.stashes.is_empty() {
            out.push_str(&format!("stashes:      {}\n", self.stashes.len()));
            for stash in self.stashes.iter().take(5) {
                out.push_str(&format!("  {stash}\n"));
            }
        }
        if !self.remote_branches.is_empty() {
            out.push_str(&format!("remote branches: {}\n", self.remote_branches.join(", ")));
        }
        out.trim_end().to_owned()
    }
}

/// Fetches all branches from `origin` (with `--prune` and hooks off), safely fast-forwards the
/// local base branch when nothing can be lost, and returns a status snapshot of the docs repo.
pub fn fetch_docs(policy: &GuardPolicy) -> Result<DocsStatus> {
    let docs = policy.docs.as_path();
    let base = &policy.docs_base_branch;
    if !git_no_hooks(&["rev-parse", "--git-dir"], Some(docs)).ok {
        bail!("{} isn't a git repository", docs.display());
    }

    let has_origin = git_no_hooks(&["remote", "get-url", "origin"], Some(docs)).ok;
    if has_origin {
        let fetched = git_no_hooks(
            &["fetch", "--quiet", "--prune", "origin", "+refs/heads/*:refs/remotes/origin/*"],
            Some(docs),
        );
        if !fetched.ok {
            bail!("git fetch failed in {}: {}", docs.display(), first_line(&fetched.err));
        }
    }

    let head = git_no_hooks(&["symbolic-ref", "--quiet", "--short", "HEAD"], Some(docs));
    let branch = head.ok.then_some(head.out).filter(|b| !b.is_empty());

    let status_out = git_no_hooks(&["status", "--porcelain"], Some(docs));
    let dirty_files: Vec<String> = if status_out.ok && !status_out.out.is_empty() {
        status_out.out.lines().map(ToOwned::to_owned).collect()
    } else {
        Vec::new()
    };

    let stash_out = git_no_hooks(&["stash", "list", "--format=%gd: %gs"], Some(docs));
    let stashes: Vec<String> = if stash_out.ok && !stash_out.out.is_empty() {
        stash_out.out.lines().map(ToOwned::to_owned).collect()
    } else {
        Vec::new()
    };

    let remote_base = format!("refs/remotes/origin/{base}");
    let local_base = format!("refs/heads/{base}");
    let base_status = if !has_origin {
        BaseStatus::NoRemote
    } else if !git_no_hooks(&["rev-parse", "--verify", "--quiet", &remote_base], Some(docs)).ok {
        BaseStatus::MissingRemoteBase
    } else if branch.as_deref() == Some(base.as_str()) {
        if !dirty_files.is_empty() {
            BaseStatus::DirtyOnBase
        } else {
            let (ahead, behind) = ahead_behind(docs, "HEAD", &remote_base).unwrap_or((0, 0));
            match (ahead, behind) {
                (0, 0) => BaseStatus::UpToDate,
                (0, behind) => {
                    let ff = git_no_hooks(&["merge", "--ff-only", "--quiet", &remote_base], Some(docs));
                    if ff.ok { BaseStatus::FastForwarded { commits: behind } } else { BaseStatus::Diverged { ahead: 0, behind } }
                }
                (ahead, 0) => BaseStatus::Ahead(ahead),
                (ahead, behind) => BaseStatus::Diverged { ahead, behind },
            }
        }
    } else {
        // Not checked out on base: fast-forward the local base ref atomically without touching the
        // working tree.
        let remote_oid = git_no_hooks(&["rev-parse", &remote_base], Some(docs)).out;
        let local_check = git_no_hooks(&["rev-parse", "--verify", "--quiet", &local_base], Some(docs));
        if !local_check.ok {
            let _ = git_no_hooks(&["update-ref", &local_base, &remote_oid], Some(docs));
            BaseStatus::FastForwarded { commits: 0 }
        } else {
            let (ahead, behind) = ahead_behind(docs, &local_base, &remote_base).unwrap_or((0, 0));
            match (ahead, behind) {
                (0, 0) => BaseStatus::UpToDate,
                (0, behind) => {
                    let updated = git_no_hooks(&["update-ref", &local_base, &remote_oid, &local_check.out], Some(docs));
                    if updated.ok { BaseStatus::FastForwarded { commits: behind } } else { BaseStatus::Diverged { ahead: 0, behind } }
                }
                (ahead, 0) => BaseStatus::Ahead(ahead),
                (ahead, behind) => BaseStatus::Diverged { ahead, behind },
            }
        }
    };

    let mut upstream = None;
    let mut vs_base = None;
    let mut already_merged = false;

    if let Some(current) = branch.as_deref().filter(|b| *b != base.as_str())
        && has_origin
    {
        let remote_branch = format!("refs/remotes/origin/{current}");
        upstream = Some(if git_no_hooks(&["rev-parse", "--verify", "--quiet", &remote_branch], Some(docs)).ok {
            match ahead_behind(docs, "HEAD", &remote_branch).unwrap_or((0, 0)) {
                (0, 0) => UpstreamStatus::UpToDate,
                (ahead, 0) => UpstreamStatus::Ahead(ahead),
                (0, behind) => UpstreamStatus::Behind(behind),
                (ahead, behind) => UpstreamStatus::Diverged { ahead, behind },
            }
        } else {
            UpstreamStatus::Unpushed
        });
        if git_no_hooks(&["rev-parse", "--verify", "--quiet", &remote_base], Some(docs)).ok {
            let (ahead, behind) = ahead_behind(docs, "HEAD", &remote_base).unwrap_or((0, 0));
            vs_base = Some((ahead, behind));
            already_merged = ahead == 0 && behind > 0;
        }
    }

    let remote_branches = if has_origin {
        let base_ref = format!("origin/{base}");
        let refs = git_no_hooks(
            &["for-each-ref", "--sort=-committerdate", "--format=%(refname:short)", "refs/remotes/origin"],
            Some(docs),
        );
        refs.out
            .lines()
            .filter(|name| !name.is_empty() && *name != "origin" && *name != "origin/HEAD" && *name != base_ref)
            .take(15)
            .map(ToOwned::to_owned)
            .collect()
    } else {
        Vec::new()
    };

    Ok(DocsStatus {
        branch,
        base_branch: base.clone(),
        dirty_files,
        stashes,
        base_status,
        upstream,
        vs_base,
        already_merged,
        remote_branches,
    })
}

/// Fetches `origin` and fast-forwards the docs repo's current branch from `origin/<branch>`.
/// Refuses a detached HEAD or uncommitted changes, and never rewrites history.
pub fn pull_docs(policy: &GuardPolicy) -> Result<String> {
    let docs = policy.docs.as_path();
    let head = git_no_hooks(&["symbolic-ref", "--quiet", "--short", "HEAD"], Some(docs));
    if !head.ok || head.out.is_empty() {
        bail!("the docs repo isn't on a branch: switch to one first (`git -C \"{}\" switch <name>`)", docs.display());
    }
    let branch = head.out;

    let status = git_no_hooks(&["status", "--porcelain"], Some(docs));
    if !status.ok {
        bail!("can't read git status in {}: {}", docs.display(), first_line(&status.err));
    }
    if !status.out.is_empty() {
        bail!(
            "the docs repo has uncommitted changes; commit them or run `git -C \"{}\" stash push -u -m \"wip\"` before pulling",
            docs.display()
        );
    }

    let fetched = git_no_hooks(
        &["fetch", "--quiet", "--prune", "origin", "+refs/heads/*:refs/remotes/origin/*"],
        Some(docs),
    );
    if !fetched.ok {
        bail!("git fetch failed: {}", first_line(&fetched.err));
    }

    let remote_ref = format!("refs/remotes/origin/{branch}");
    if !git_no_hooks(&["rev-parse", "--verify", "--quiet", &remote_ref], Some(docs)).ok {
        return Ok(format!("origin has no '{branch}' branch yet (nothing to pull)"));
    }

    let before = git_no_hooks(&["rev-parse", "HEAD"], Some(docs)).out;
    let merged = git_no_hooks(&["merge", "--ff-only", "--quiet", &remote_ref], Some(docs));
    if !merged.ok {
        let (ahead, behind) = ahead_behind(docs, "HEAD", &remote_ref).unwrap_or((0, 0));
        bail!(
            "can't fast-forward '{branch}' from origin/{branch} (diverged: {ahead} ahead, {behind} behind); \
             run `git -C \"{}\" merge origin/{branch}`, resolve any conflicts, commit, then push",
            docs.display()
        );
    }
    let after = git_no_hooks(&["rev-parse", "HEAD"], Some(docs)).out;
    if before == after {
        Ok(format!("{branch} is already up to date with origin/{branch}"))
    } else {
        Ok(format!("fast-forwarded {branch} ({}..{})", short_oid(&before), short_oid(&after)))
    }
}

/// Pushes the docs repo's current branch to the same name on `origin` and sets it as the
/// upstream. Refuses a detached HEAD and the base branch, and never forces. Returns git's
/// report, which holds GitHub's "create a pull request" link.
pub fn push_docs(policy: &GuardPolicy) -> Result<String> {
    let docs = policy.docs.as_path();
    let head = git_no_hooks(&["symbolic-ref", "--quiet", "--short", "HEAD"], Some(docs));
    if !head.ok || head.out.is_empty() {
        bail!("the docs repo isn't on a branch: switch to one (`git switch -c <name>`) and commit there");
    }
    let branch = head.out;
    if branch == policy.docs_base_branch {
        bail!(
            "{branch} is the docs repo's base branch, which changes only through a reviewed PR: \
             move the work to a new branch (`git switch -c <name>`) and push that"
        );
    }

    let refspec = format!("HEAD:refs/heads/{branch}");
    let args = ["push", "--recurse-submodules=no", "--set-upstream", "origin", &refspec];
    let pushed = git_no_hooks(&args, Some(docs));
    if !pushed.ok {
        let lower = pushed.err.to_lowercase();
        let hint = if lower.contains("non-fast-forward") || lower.contains("fetch first") || lower.contains("rejected") {
            format!(
                " (remote branch has newer commits; run `aiwf docs pull {}` or `aiwf docs fetch {}` and merge origin/{branch})",
                policy.workspace.join(POLICY_FILE).display(),
                policy.workspace.join(POLICY_FILE).display(),
            )
        } else {
            String::new()
        };
        bail!("git push failed: {}{hint}", pushed.err);
    }
    Ok([pushed.out, pushed.err].join("\n").trim().to_owned())
}

/// Parsed contents of `<workspace>/.aiwf/pr.md`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrDraft {
    pub title: String,
    pub body: String,
    pub draft: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PrFrontmatter {
    title: String,
    #[serde(default)]
    draft: Option<bool>,
}

/// Parses `<workspace>/.aiwf/pr.md`. Accepts either YAML frontmatter (`title:` and optional
/// `draft: true|false`) followed by the markdown body, or a plain markdown document whose first
/// non-empty line is `# <title>`.
pub fn parse_pr_draft(text: &str) -> Result<PrDraft> {
    let trimmed = text.trim_start_matches('\u{feff}');
    let (title, body, draft) = if trimmed.starts_with("---\n") || trimmed.starts_with("---\r\n") {
        let (yaml, body) = split(trimmed).map_err(anyhow::Error::msg)?;
        let header: PrFrontmatter = serde_norway::from_str(yaml)
            .context("invalid frontmatter in .aiwf/pr.md (expected `title:` and optional `draft: true|false`)")?;
        (header.title.trim().to_owned(), body.trim().to_owned(), header.draft)
    } else {
        let mut lines = trimmed.lines().skip_while(|line| line.trim().is_empty());
        let first = lines.next().unwrap_or_default().trim();
        let Some(title) = first.strip_prefix("# ").map(str::trim) else {
            bail!(
                ".aiwf/pr.md must start with YAML frontmatter (`title:` and optional `draft:`) \
                 or a `# <PR title>` heading"
            );
        };
        let body = lines.collect::<Vec<_>>().join("\n").trim().to_owned();
        (title.to_owned(), body, None)
    };

    if title.is_empty() {
        bail!(".aiwf/pr.md has an empty PR title");
    }
    if title.contains('\n') || title.contains('\r') {
        bail!(".aiwf/pr.md title must be a single line");
    }
    Ok(PrDraft { title, body, draft })
}

/// Output of running `gh`.
#[derive(Debug, Clone)]
pub struct GhOutput {
    pub ok: bool,
    pub not_found: bool,
    pub out: String,
    pub err: String,
}

/// Runs `gh <args>` in `cwd`, optionally piping `stdin` into it.
pub fn run_gh(args: &[&str], cwd: &Path, stdin: Option<&str>) -> GhOutput {
    let mut command = Command::new("gh");
    command
        .args(args)
        .current_dir(cwd)
        .env("GH_PROMPT_DISABLED", "1")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if stdin.is_some() {
        command.stdin(Stdio::piped());
    } else {
        command.stdin(Stdio::null());
    }
    match command.spawn() {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => GhOutput {
            ok: false,
            not_found: true,
            out: String::new(),
            err: "gh isn't installed".to_owned(),
        },
        Err(error) => GhOutput {
            ok: false,
            not_found: false,
            out: String::new(),
            err: error.to_string(),
        },
        Ok(mut child) => {
            if let Some(input) = stdin
                && let Some(mut handle) = child.stdin.take()
            {
                let _ = handle.write_all(input.as_bytes());
            }
            match child.wait_with_output() {
                Ok(output) => GhOutput {
                    ok: output.status.success(),
                    not_found: false,
                    out: String::from_utf8_lossy(&output.stdout).trim().to_owned(),
                    err: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
                },
                Err(error) => GhOutput {
                    ok: false,
                    not_found: false,
                    out: String::new(),
                    err: error.to_string(),
                },
            }
        }
    }
}

/// Pushes the docs repo's current branch, then creates or updates its GitHub PR from
/// `<workspace>/.aiwf/pr.md`. Removes `.aiwf/pr.md` after a successful create/update so an old
/// draft isn't accidentally reused on a later branch. A cloud session's proxy refuses GitHub's
/// GraphQL API, which `gh pr` uses, so there it goes through REST.
pub fn open_or_update_pr(policy: &GuardPolicy) -> Result<String> {
    if in_cloud() { open_or_update_pr_rest_with(policy, &run_gh) } else { open_or_update_pr_with(policy, &run_gh) }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExistingPr {
    number: u64,
    url: String,
    #[serde(default)]
    is_draft: bool,
}

/// Callable interface for running `gh`, injectable in tests.
pub type GhRunner<'a> = dyn Fn(&[&str], &Path, Option<&str>) -> GhOutput + 'a;

/// A docs branch that's pushed and ready for its PR.
struct PushedBranch {
    branch: String,
    draft: PrDraft,
    draft_path: PathBuf,
    push_output: String,
}

/// Reads the PR draft and pushes the current docs branch. Refuses the base branch.
fn push_for_pr(policy: &GuardPolicy) -> Result<PushedBranch> {
    let draft_path = policy.workspace.join(PR_DRAFT_FILE);
    let raw = std::fs::read_to_string(&draft_path).with_context(|| {
        format!(
            "can't read {}: write the PR title and body there before running `aiwf docs pr`",
            draft_path.display()
        )
    })?;
    let draft = parse_pr_draft(&raw)?;

    let docs = policy.docs.as_path();
    let head = git_no_hooks(&["symbolic-ref", "--quiet", "--short", "HEAD"], Some(docs));
    if !head.ok || head.out.is_empty() {
        bail!("the docs repo isn't on a branch: switch to one (`git switch -c <name>`) and commit there");
    }
    let branch = head.out;
    if branch == policy.docs_base_branch {
        bail!(
            "{branch} is the docs repo's base branch, which changes only through a reviewed PR: \
             move the work to a new branch (`git switch -c <name>`) first"
        );
    }

    // Push first so the remote branch always matches HEAD before opening or editing the PR.
    let push_output = push_docs(policy)?;
    Ok(PushedBranch { branch, draft, draft_path, push_output })
}

/// Testable core of [`open_or_update_pr`].
pub fn open_or_update_pr_with(policy: &GuardPolicy, gh: &GhRunner<'_>) -> Result<String> {
    let docs = policy.docs.as_path();
    let PushedBranch { branch, draft, draft_path, push_output } = push_for_pr(policy)?;

    // Verify gh is installed and authenticated. If not, the push still succeeded, so return a
    // helpful fallback message containing GitHub's push link.
    let auth = gh(&["auth", "status"], docs, None);
    if auth.not_found {
        return Ok(format!(
            "pushed {branch}, but `gh` (GitHub CLI) isn't installed so the PR couldn't be opened automatically. \
             Install `gh` and run `gh auth login`, or open the PR from the link below:\n{push_output}"
        ));
    }
    if !auth.ok {
        return Ok(format!(
            "pushed {branch}, but `gh` isn't logged in ({}). Run `gh auth login`, or open the PR from the link below:\n{push_output}",
            first_line(&auth.err)
        ));
    }

    let listed = gh(
        &[
            "pr",
            "list",
            "--head",
            &branch,
            "--base",
            &policy.docs_base_branch,
            "--state",
            "open",
            "--json",
            "number,url,isDraft",
        ],
        docs,
        None,
    );
    if !listed.ok {
        bail!("gh pr list failed: {}", first_line(&listed.err));
    }
    let existing: Vec<ExistingPr> = serde_json::from_str(&listed.out)
        .with_context(|| format!("unexpected JSON from `gh pr list`: {}", first_line(&listed.out)))?;

    let title_flag = format!("--title={}", draft.title);
    let result = if let Some(pr) = existing.first() {
        let number = pr.number.to_string();
        let edited = gh(&["pr", "edit", &number, &title_flag, "--body-file", "-"], docs, Some(&draft.body));
        if !edited.ok {
            bail!("gh pr edit #{number} failed: {}", first_line(&edited.err));
        }
        let mut ready_note = "";
        if draft.draft == Some(false) && pr.is_draft {
            let ready = gh(&["pr", "ready", &number], docs, None);
            if !ready.ok {
                bail!("updated PR #{number}, but `gh pr ready` failed: {}", first_line(&ready.err));
            }
            ready_note = " (marked ready for review)";
        }
        format!("updated PR #{number}{ready_note}: {}", pr.url)
    } else {
        let mut args = vec![
            "pr",
            "create",
            "--base",
            policy.docs_base_branch.as_str(),
            "--head",
            branch.as_str(),
            title_flag.as_str(),
            "--body-file",
            "-",
        ];
        if draft.draft == Some(true) {
            args.push("--draft");
        }
        let created = gh(&args, docs, Some(&draft.body));
        if !created.ok {
            bail!("gh pr create failed: {}", first_line(&created.err));
        }
        let url = created.out.lines().last().unwrap_or(&created.out).trim();
        let label = if draft.draft == Some(true) { "created draft PR" } else { "created PR" };
        format!("{label}: {url}")
    };

    let _ = std::fs::remove_file(&draft_path);
    Ok(result)
}

/// Inspects the current docs branch's GitHub PR (status, CI checks, reviews, inline review
/// comments and conversation comments), or lists open PRs when checked out on the base branch.
pub fn view_pr(policy: &GuardPolicy) -> Result<String> {
    if in_cloud() { view_pr_rest_with(policy, &run_gh) } else { view_pr_with(policy, &run_gh) }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct OpenPrRow {
    number: u64,
    title: String,
    head_ref_name: String,
    #[serde(default)]
    is_draft: bool,
    url: String,
    #[serde(default)]
    review_decision: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PrLookup {
    number: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PrDetail {
    number: u64,
    title: String,
    state: String,
    #[serde(default)]
    is_draft: bool,
    url: String,
    base_ref_name: String,
    head_ref_name: String,
    #[serde(default)]
    merge_state_status: String,
    #[serde(default)]
    review_decision: String,
    #[serde(default)]
    status_check_rollup: Vec<StatusCheck>,
    #[serde(default)]
    comments: Vec<IssueComment>,
    #[serde(default)]
    reviews: Vec<PrReview>,
}

#[derive(Deserialize)]
struct StatusCheck {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    context: Option<String>,
    #[serde(default)]
    conclusion: Option<String>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    state: Option<String>,
}

#[derive(Deserialize)]
struct GhAuthor {
    login: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct IssueComment {
    author: Option<GhAuthor>,
    #[serde(default)]
    body: String,
    #[serde(default)]
    created_at: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PrReview {
    author: Option<GhAuthor>,
    #[serde(default)]
    state: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    submitted_at: String,
}

#[derive(Deserialize)]
struct InlineComment {
    user: Option<GhAuthor>,
    #[serde(default)]
    path: String,
    line: Option<u64>,
    original_line: Option<u64>,
    #[serde(default)]
    body: String,
    #[serde(default)]
    created_at: String,
}

/// Testable core of [`view_pr`].
pub fn view_pr_with(policy: &GuardPolicy, gh: &GhRunner<'_>) -> Result<String> {
    let docs = policy.docs.as_path();
    let head = git_no_hooks(&["symbolic-ref", "--quiet", "--short", "HEAD"], Some(docs));
    if !head.ok || head.out.is_empty() {
        bail!("the docs repo isn't on a branch: switch to one first");
    }
    let branch = head.out;

    let auth = gh(&["auth", "status"], docs, None);
    if auth.not_found {
        bail!("`gh` (GitHub CLI) isn't installed; install it and run `gh auth login` to read docs PRs");
    }
    if !auth.ok {
        bail!("`gh` isn't logged in ({}); run `gh auth login`", first_line(&auth.err));
    }

    if branch == policy.docs_base_branch {
        let listed = gh(
            &[
                "pr",
                "list",
                "--state",
                "open",
                "--limit",
                "15",
                "--json",
                "number,title,headRefName,isDraft,url,reviewDecision",
            ],
            docs,
            None,
        );
        if !listed.ok {
            bail!("gh pr list failed: {}", first_line(&listed.err));
        }
        let rows: Vec<OpenPrRow> = serde_json::from_str(&listed.out)
            .with_context(|| format!("unexpected JSON from `gh pr list`: {}", first_line(&listed.out)))?;
        return Ok(render_open_prs(&branch, &rows));
    }

    let lookup = gh(
        &["pr", "list", "--head", &branch, "--state", "all", "--limit", "1", "--json", "number"],
        docs,
        None,
    );
    if !lookup.ok {
        bail!("gh pr list failed: {}", first_line(&lookup.err));
    }
    let matches: Vec<PrLookup> = serde_json::from_str(&lookup.out)
        .with_context(|| format!("unexpected JSON from `gh pr list`: {}", first_line(&lookup.out)))?;
    let Some(pr) = matches.first() else {
        return Ok(format!("No PR exists yet for branch '{branch}'."));
    };

    let number = pr.number.to_string();
    let viewed = gh(
        &[
            "pr",
            "view",
            &number,
            "--json",
            "number,title,state,isDraft,url,baseRefName,headRefName,mergeStateStatus,reviewDecision,statusCheckRollup,comments,reviews",
        ],
        docs,
        None,
    );
    if !viewed.ok {
        bail!("gh pr view #{number} failed: {}", first_line(&viewed.err));
    }
    let detail: PrDetail = serde_json::from_str(&viewed.out)
        .with_context(|| format!("unexpected JSON from `gh pr view`: {}", first_line(&viewed.out)))?;

    let api_path = format!("repos/{{owner}}/{{repo}}/pulls/{number}/comments");
    let inline_out = gh(&["api", &api_path], docs, None);
    let inline_comments: Vec<InlineComment> = if inline_out.ok && !inline_out.out.is_empty() {
        serde_json::from_str(&inline_out.out).unwrap_or_default()
    } else {
        Vec::new()
    };
    Ok(render_pr(&detail, &inline_comments))
}

/// The open docs PRs, for display on the base branch.
fn render_open_prs(branch: &str, rows: &[OpenPrRow]) -> String {
    if rows.is_empty() {
        return "No open PRs in the docs repo.".to_owned();
    }
    let mut out = format!("Open PRs in docs repo (currently on base branch `{branch}`):\n");
    for pr in rows {
        let draft = if pr.is_draft { " [draft]" } else { "" };
        let review = if pr.review_decision.is_empty() { String::new() } else { format!(" ({})", pr.review_decision) };
        out.push_str(&format!("- #{} `{}`{draft}{review}: {} — {}\n", pr.number, pr.head_ref_name, pr.title, pr.url));
    }
    out.trim_end().to_owned()
}

/// One PR with its checks, reviews and comments, for display.
fn render_pr(detail: &PrDetail, inline_comments: &[InlineComment]) -> String {
    let draft_tag = if detail.is_draft { " [draft]" } else { "" };
    let mut out = format!(
        "# PR #{}: {}{draft_tag}\n\n\
         - **URL:** {}\n\
         - **State:** {}\n\
         - **Branches:** `{}` → `{}`\n",
        detail.number, detail.title, detail.url, detail.state, detail.head_ref_name, detail.base_ref_name
    );
    if !detail.merge_state_status.is_empty() {
        out.push_str(&format!("- **Merge state:** {}\n", detail.merge_state_status));
    }
    if !detail.review_decision.is_empty() {
        out.push_str(&format!("- **Review decision:** {}\n", detail.review_decision));
    }

    if !detail.status_check_rollup.is_empty() {
        out.push_str("\n## Checks\n");
        for check in &detail.status_check_rollup {
            let name = check.name.as_deref().or(check.context.as_deref()).unwrap_or("check");
            let outcome = check
                .conclusion
                .as_deref()
                .filter(|s| !s.is_empty())
                .or(check.state.as_deref().filter(|s| !s.is_empty()))
                .or(check.status.as_deref().filter(|s| !s.is_empty()))
                .unwrap_or("UNKNOWN");
            out.push_str(&format!("- `{name}`: {outcome}\n"));
        }
    }

    let notable_reviews: Vec<&PrReview> = detail
        .reviews
        .iter()
        .filter(|r| !r.body.trim().is_empty() || r.state == "CHANGES_REQUESTED" || r.state == "APPROVED")
        .collect();
    if !notable_reviews.is_empty() {
        out.push_str("\n## Reviews\n");
        for review in notable_reviews {
            let who = review.author.as_ref().map_or("unknown", |a| a.login.as_str());
            let date = short_date(&review.submitted_at);
            out.push_str(&format!("- **@{who}** ({}, {date})", review.state));
            if !review.body.trim().is_empty() {
                out.push_str(&format!(": {}", review.body.trim()));
            }
            out.push('\n');
        }
    }

    if !inline_comments.is_empty() {
        out.push_str("\n## Inline review comments\n");
        for comment in inline_comments {
            let who = comment.user.as_ref().map_or("unknown", |a| a.login.as_str());
            let loc = match comment.line.or(comment.original_line) {
                Some(line) => format!("{}:{line}", comment.path),
                None => comment.path.clone(),
            };
            let date = short_date(&comment.created_at);
            out.push_str(&format!("- **`{loc}`** (@{who}, {date}): {}\n", comment.body.trim()));
        }
    }

    if !detail.comments.is_empty() {
        out.push_str("\n## Conversation comments\n");
        for comment in &detail.comments {
            let who = comment.author.as_ref().map_or("unknown", |a| a.login.as_str());
            let date = short_date(&comment.created_at);
            out.push_str(&format!("- **@{who}** ({date}): {}\n", comment.body.trim()));
        }
    }

    out.trim_end().to_owned()
}

// ---------------------------------------------------------------- PRs over GitHub's REST API

/// A PR as GitHub's REST API returns it. `mergeable_state` comes only with a single PR.
#[derive(Deserialize)]
struct RestPr {
    number: u64,
    title: String,
    state: String,
    #[serde(default)]
    draft: bool,
    html_url: String,
    merged_at: Option<String>,
    mergeable_state: Option<String>,
    head: RestRef,
    base: RestRef,
}

#[derive(Deserialize)]
struct RestRef {
    #[serde(rename = "ref")]
    name: String,
    sha: String,
}

#[derive(Deserialize)]
struct RestReview {
    user: Option<GhAuthor>,
    state: String,
    body: Option<String>,
    submitted_at: Option<String>,
}

#[derive(Deserialize)]
struct RestComment {
    user: Option<GhAuthor>,
    body: Option<String>,
    created_at: String,
}

#[derive(Deserialize)]
struct RestChecks {
    check_runs: Vec<StatusCheck>,
}

/// The docs repo on GitHub, reached with `gh api`.
struct RestRepo<'a> {
    owner: String,
    name: String,
    docs: &'a Path,
    gh: &'a GhRunner<'a>,
}

impl<'a> RestRepo<'a> {
    fn of(docs: &'a Path, gh: &'a GhRunner<'a>) -> Result<Self> {
        let origin = git_no_hooks(&["config", "--get", "remote.origin.url"], Some(docs)).out;
        let Some((owner, name)) = remote_slug(&origin) else {
            bail!("can't tell the docs repo's GitHub owner and name from its origin '{origin}'");
        };
        Ok(Self { owner: owner.to_owned(), name: name.to_owned(), docs, gh })
    }

    fn call<T: DeserializeOwned>(&self, args: &[&str], path: &str, body: Option<&Value>) -> Result<T> {
        let url = format!("repos/{}/{}/{path}", self.owner, self.name);
        let args = [&["api", url.as_str()], args].concat();
        let answer = (self.gh)(&args, self.docs, body.map(Value::to_string).as_deref());
        if !answer.ok {
            bail!("GitHub refused {path}: {}", first_line(&answer.err));
        }
        serde_json::from_str(&answer.out).with_context(|| format!("unexpected JSON from GitHub for {path}: {}", first_line(&answer.out)))
    }

    /// `GET path`, with `query` as `name=value` pairs that `gh` encodes.
    fn get<T: DeserializeOwned>(&self, path: &str, query: &[&str]) -> Result<T> {
        let mut args = vec!["-X", "GET", "-f", "per_page=100"];
        args.extend(query.iter().flat_map(|pair| ["-f", *pair]));
        self.call(&args, path, None)
    }

    fn send<T: DeserializeOwned>(&self, method: &str, path: &str, body: &Value) -> Result<T> {
        self.call(&["-X", method, "--input", "-"], path, Some(body))
    }

    /// `head=` for this repo's `branch`.
    fn head(&self, branch: &str) -> String {
        format!("head={}:{branch}", self.owner)
    }
}

/// [`open_or_update_pr_with`] over REST. REST can't take a PR out of draft, so it says when a
/// person has to.
pub fn open_or_update_pr_rest_with(policy: &GuardPolicy, gh: &GhRunner<'_>) -> Result<String> {
    let PushedBranch { branch, draft, draft_path, .. } = push_for_pr(policy)?;
    let repo = RestRepo::of(&policy.docs, gh)?;
    let base = &policy.docs_base_branch;
    let open: Vec<RestPr> = repo
        .get("pulls", &["state=open", &repo.head(&branch), &format!("base={base}")])
        .with_context(|| format!("pushed {branch}, but couldn't look for its PR"))?;

    let result = if let Some(pr) = open.first() {
        let path = format!("pulls/{}", pr.number);
        let _: RestPr = repo.send("PATCH", &path, &json!({ "title": draft.title, "body": draft.body }))?;
        let note = if draft.draft == Some(false) && pr.draft {
            " (still a draft: mark it ready for review on GitHub, which a cloud session can't do)"
        } else {
            ""
        };
        format!("updated PR #{}{note}: {}", pr.number, pr.html_url)
    } else {
        let is_draft = draft.draft == Some(true);
        let body = json!({ "title": draft.title, "body": draft.body, "head": branch, "base": base, "draft": is_draft });
        let pr: RestPr = repo.send("POST", "pulls", &body).with_context(|| format!("pushed {branch}, but couldn't open its PR"))?;
        format!("{}: {}", if is_draft { "created draft PR" } else { "created PR" }, pr.html_url)
    };

    let _ = std::fs::remove_file(&draft_path);
    Ok(result)
}

/// [`view_pr_with`] over REST, which has no overall review decision: the reviews show it.
pub fn view_pr_rest_with(policy: &GuardPolicy, gh: &GhRunner<'_>) -> Result<String> {
    let docs = policy.docs.as_path();
    let head = git_no_hooks(&["symbolic-ref", "--quiet", "--short", "HEAD"], Some(docs));
    if !head.ok || head.out.is_empty() {
        bail!("the docs repo isn't on a branch: switch to one first");
    }
    let branch = head.out;
    let repo = RestRepo::of(docs, gh)?;

    if branch == policy.docs_base_branch {
        let open: Vec<RestPr> = repo.get("pulls", &["state=open"])?;
        let rows: Vec<OpenPrRow> = open
            .into_iter()
            .map(|pr| OpenPrRow {
                number: pr.number,
                title: pr.title,
                head_ref_name: pr.head.name,
                is_draft: pr.draft,
                url: pr.html_url,
                review_decision: String::new(),
            })
            .collect();
        return Ok(render_open_prs(&branch, &rows));
    }

    let matches: Vec<RestPr> = repo.get("pulls", &["state=all", &repo.head(&branch)])?;
    let Some(found) = matches.first() else {
        return Ok(format!("No PR exists yet for branch '{branch}'."));
    };
    let number = found.number;
    let pr: RestPr = repo.get(&format!("pulls/{number}"), &[])?;
    let reviews: Vec<RestReview> = repo.get(&format!("pulls/{number}/reviews"), &[])?;
    let inline: Vec<InlineComment> = repo.get(&format!("pulls/{number}/comments"), &[])?;
    let comments: Vec<RestComment> = repo.get(&format!("issues/{number}/comments"), &[])?;
    // Checks need a permission of their own, so a PR is still shown without them.
    let checks = repo.get(&format!("commits/{}/check-runs", pr.head.sha), &[]).map_or_else(|_| Vec::new(), |checks: RestChecks| checks.check_runs);

    let detail = PrDetail {
        number,
        title: pr.title,
        state: if pr.merged_at.is_some() { "MERGED".to_owned() } else { pr.state.to_uppercase() },
        is_draft: pr.draft,
        url: pr.html_url,
        base_ref_name: pr.base.name,
        head_ref_name: pr.head.name,
        merge_state_status: pr.mergeable_state.unwrap_or_default().to_uppercase(),
        review_decision: String::new(),
        status_check_rollup: checks,
        comments: comments
            .into_iter()
            .map(|comment| IssueComment { author: comment.user, body: comment.body.unwrap_or_default(), created_at: comment.created_at })
            .collect(),
        reviews: reviews
            .into_iter()
            .map(|review| PrReview {
                author: review.user,
                state: review.state,
                body: review.body.unwrap_or_default(),
                submitted_at: review.submitted_at.unwrap_or_default(),
            })
            .collect(),
    };
    Ok(render_pr(&detail, &inline))
}

fn ahead_behind(docs: &Path, left: &str, right: &str) -> Option<(u64, u64)> {
    let range = format!("{left}...{right}");
    let out = git_no_hooks(&["rev-list", "--left-right", "--count", &range], Some(docs));
    if !out.ok {
        return None;
    }
    let mut parts = out.out.split_whitespace();
    let ahead = parts.next()?.parse().ok()?;
    let behind = parts.next()?.parse().ok()?;
    Some((ahead, behind))
}

fn short_oid(oid: &str) -> &str {
    &oid[..oid.len().min(10)]
}

fn short_date(iso: &str) -> &str {
    iso.get(..10).unwrap_or(iso)
}

//! `aiwf guard`: an **advisory** Bash hook. It refuses common commands the workspace forbids (git
//! writes, naming protected files, `rm`/`mv`/… into a code repo) with a message explaining why.
//!
//! It is string parsing, so it's easy to get around (`sh -c`, globs, variables, `cd x && …`). It
//! is not the boundary. The boundary is Claude Code's sandbox, which `aiwf sync` configures in the
//! workspace settings (see [`crate::settings`]) and the OS enforces.

use crate::paths::resolve;
use globset::{Glob, GlobMatcher};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// What the guard enforces in one workspace. Written by `aiwf sync` to `.aiwf/guard.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GuardPolicy {
    pub workspace: PathBuf,
    /// Absolute paths of the read-only code repos.
    pub code_repos: Vec<PathBuf>,
    /// Glob patterns from `workflow.yaml` `deny`, e.g. `**/.env*`.
    pub deny: Vec<String>,
}

/// git subcommands that only read. Anything else is refused.
const READ_ONLY_GIT: &[&str] = &[
    "status", "log", "diff", "show", "blame", "grep", "ls-files", "ls-tree", "rev-parse", "rev-list",
    "describe", "shortlog", "cat-file", "name-rev", "branch", "remote", "config", "for-each-ref", "merge-base",
];
const BRANCH_WRITE_FLAGS: &[&str] = &[
    "-d", "-D", "-m", "-M", "-c", "-C", "-f", "-u", "--delete", "--move", "--copy", "--force",
    "--set-upstream-to", "--unset-upstream", "--edit-description",
];
/// `git branch` flags that put it in list mode, where a bare argument is a pattern or a commit,
/// never a new branch name.
const BRANCH_LIST_FLAGS: &[&str] =
    &["-l", "--list", "--contains", "--no-contains", "--merged", "--no-merged", "--points-at"];
const REMOTE_READ_ARGS: &[&str] = &["-v", "--verbose", "get-url", "show"];
const CONFIG_READ_FLAGS: &[&str] = &["--get", "--get-all", "--get-regexp", "--list", "-l"];

/// Commands that change files. Blocked when they target a code repo.
const MUTATORS: &[&str] = &[
    "rm", "rmdir", "unlink", "mv", "cp", "install", "ln", "touch", "mkdir", "truncate", "chmod", "chown", "dd", "shred",
];
/// For these, only the last argument (the destination) is written to.
const DESTINATION_ONLY: &[&str] = &["cp", "install", "ln"];

static SEGMENT_SPLIT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"&&|\|\||[;|\n`()]|\$\(").expect("valid pattern"));
static WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#""[^"]*"|'[^']*'|\S+"#).expect("valid pattern"));
static ASSIGNMENT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z_][A-Za-z0-9_]*=").expect("valid pattern"));

/// Returns why `command` is refused, or `None` if it may run. `cwd` resolves relative paths.
pub fn check_command(command: &str, cwd: &Path, policy: &GuardPolicy) -> Option<String> {
    let deny: Vec<GlobMatcher> = policy
        .deny
        .iter()
        .filter_map(|pattern| Glob::new(pattern.rsplit('/').next().unwrap_or(pattern)).ok())
        .map(|glob| glob.compile_matcher())
        .collect();

    SEGMENT_SPLIT
        .split(command)
        .map(tokenize)
        .find_map(|words| {
            check_git(&words)
                .or_else(|| check_secrets(&words, &deny, policy))
                .or_else(|| check_mutation(&words, cwd, policy))
        })
}

fn check_git(words: &[String]) -> Option<String> {
    let program = words.first()?;
    if program != "git" && !program.ends_with("/git") {
        return None;
    }

    let mut index = 1;
    while let Some(word) = words.get(index).filter(|word| word.starts_with('-')) {
        index += if word == "-C" || word == "-c" { 2 } else { 1 };
    }
    let sub = words.get(index)?.as_str();
    let args = &words[index + 1..];
    let has = |list: &[&str], arg: &String| list.contains(&arg.as_str());

    let refused = !READ_ONLY_GIT.contains(&sub)
        || (sub == "branch" && branch_writes(args))
        || (sub == "remote" && args.first().is_some_and(|arg| !has(REMOTE_READ_ARGS, arg)))
        || (sub == "config" && !args.iter().any(|arg| has(CONFIG_READ_FLAGS, arg)));

    refused.then(|| format!("git {sub} is blocked: the agent is read-only in this workspace. Ask the engineer to run it."))
}

/// Whether `git branch <args>` could change a branch: a write flag, or a bare argument (a new
/// branch name) outside list mode.
fn branch_writes(args: &[String]) -> bool {
    let flag = |arg: &String| arg.split('=').next().unwrap_or(arg).to_owned();
    let listing = args.iter().any(|arg| BRANCH_LIST_FLAGS.contains(&flag(arg).as_str()));
    args.iter().any(|arg| BRANCH_WRITE_FLAGS.contains(&arg.as_str()) || (!listing && !arg.starts_with('-')))
}

fn check_secrets(words: &[String], deny: &[GlobMatcher], policy: &GuardPolicy) -> Option<String> {
    words.iter().find_map(|word| {
        let name = Path::new(word.trim_start_matches(['<', '>'])).file_name()?.to_str()?;
        deny.iter().any(|glob| glob.is_match(name)).then(|| {
            format!(
                "'{word}' matches a protected path ({}). Secrets and dumps stay out of the agent's context.",
                policy.deny.join(", ")
            )
        })
    })
}

fn check_mutation(words: &[String], cwd: &Path, policy: &GuardPolicy) -> Option<String> {
    let (program, rest) = words.split_first()?;
    let name = Path::new(program).file_name()?.to_str()?;
    if !MUTATORS.contains(&name) {
        return None;
    }

    let paths: Vec<&String> = rest.iter().filter(|arg| !arg.starts_with('-')).collect();
    let targets = if DESTINATION_ONLY.contains(&name) { &paths[paths.len().saturating_sub(1)..] } else { &paths[..] };
    targets.iter().find_map(|target| {
        let absolute = resolve(cwd, Path::new(target.as_str()));
        let repo = policy.code_repos.iter().find(|repo| absolute.starts_with(repo))?;
        let repo_name = repo.file_name().and_then(|name| name.to_str()).unwrap_or_default();
        Some(format!("{program} would change {target}, inside the read-only repo {repo_name}."))
    })
}

/// Splits one simple command into words, dropping quotes and leading `VAR=value` assignments.
fn tokenize(segment: &str) -> Vec<String> {
    WORD.find_iter(segment)
        .map(|word| {
            let word = word.as_str();
            let quoted = word.len() >= 2
                && ((word.starts_with('"') && word.ends_with('"')) || (word.starts_with('\'') && word.ends_with('\'')));
            if quoted { word[1..word.len() - 1].to_owned() } else { word.to_owned() }
        })
        .skip_while(|word| ASSIGNMENT.is_match(word))
        .collect()
}

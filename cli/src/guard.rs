//! `aiwf guard`: an **advisory** Bash hook. It refuses common commands the workspace forbids (git
//! writes outside the docs repo, naming protected files, `rm`/`mv`/… into a code repo) with a
//! message explaining why. In the docs repo the agent may branch, stage, commit, merge and stash
//! (without dropping); remote and PR operations run through `aiwf docs` ([`crate::docs`]), never
//! plain `git fetch`/`pull`/`push`.
//!
//! It also approves the workflow's own commands (the `aiwf` and `codegraph` reads, read-only git,
//! the docs repo's safe local git and `aiwf docs` calls), so the engineer isn't asked about each
//! one. It approves only a command it fully understands; anything else gets Claude Code's normal
//! prompt.
//!
//! It is string parsing, so its refusals are easy to get around (`sh -c`, globs, variables,
//! `cd x && …`). It is not the boundary. The boundary is Claude Code's sandbox, which `aiwf sync`
//! configures in the workspace settings (see [`crate::settings`]) and the OS enforces.

use crate::config::CONFIG_FILE;
use crate::schema::DocsStoreKind;
use crate::paths::{expand_home, resolve};
use crate::settings::{POLICY_FILE, PRIVATE_HOME_PATHS, WRITABLE_IN_REPO, auto_approved_docs_subcommands};
use globset::{GlobBuilder, GlobMatcher};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

fn is_git(store: &DocsStoreKind) -> bool {
    *store == DocsStoreKind::Git
}

/// What the guard enforces in one workspace. Written by `aiwf sync` to `.aiwf/guard.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GuardPolicy {
    pub workspace: PathBuf,
    /// Absolute paths of the read-only code repos.
    pub code_repos: Vec<PathBuf>,
    /// Absolute path of the docs repo, the one repo the agent may commit in.
    pub docs: PathBuf,
    /// The docs repo's base branch, which `aiwf docs push` refuses to push. Empty for a docs
    /// store that isn't git.
    pub docs_base_branch: String,
    /// Where the documents live (`docs.store`). Policies written before 0.7 are git.
    #[serde(default, skip_serializing_if = "is_git")]
    pub docs_store: DocsStoreKind,
    /// Glob patterns from `aiwf.yaml` `deny`, matched against workspace-relative paths, e.g.
    /// `**/.env*` or `acme-api/secrets/**`.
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
/// `git branch` flags refused even in the docs repo: force-delete, rename, copy, force or
/// upstream edits. Safe merged-only delete (`-d` / `--delete`) is allowed in the docs repo.
const DOCS_BRANCH_REFUSED_FLAGS: &[&str] = &[
    "-D", "-m", "-M", "-c", "-C", "-f", "-u", "--move", "--copy", "--force",
    "--set-upstream-to", "--unset-upstream", "--edit-description",
];
/// `git branch` flags that put it in list mode, where a bare argument is a pattern or a commit,
/// never a new branch name.
const BRANCH_LIST_FLAGS: &[&str] =
    &["-l", "--list", "--contains", "--no-contains", "--merged", "--no-merged", "--points-at"];
/// git subcommands that change only the local docs repo, on top of [`READ_ONLY_GIT`].
const DOCS_GIT: &[&str] = &["add", "commit", "switch", "branch", "merge", "stash"];
/// `git stash` actions that permanently discard saved work.
const STASH_REFUSED_ACTIONS: &[&str] = &["drop", "clear"];
/// `git switch` flags that can throw away work: resetting a branch or discarding changes.
const SWITCH_DISCARD_FLAGS: &[&str] = &["-C", "--force-create", "-f", "--force", "--discard-changes"];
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

/// The guard's answer for one Bash command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// Refused, with the reason shown to the agent.
    Block(String),
    /// A workflow command: it runs without a prompt.
    Approve,
    /// Neither: Claude Code's own permission rules decide.
    Defer,
}

/// Judges `command` run from `cwd`: a refusal wins, then approval of a workflow command.
pub fn judge(command: &str, cwd: &Path, policy: &GuardPolicy) -> Verdict {
    match check_command(command, cwd, policy) {
        Some(reason) => Verdict::Block(reason),
        None if approves(command, cwd, policy) => Verdict::Approve,
        None => Verdict::Defer,
    }
}

/// Returns why `command` is refused, or `None` if it may run. `cwd` resolves relative paths.
pub fn check_command(command: &str, cwd: &Path, policy: &GuardPolicy) -> Option<String> {
    let deny = deny_globs(policy);

    SEGMENT_SPLIT
        .split(command)
        .map(tokenize)
        .find_map(|words| {
            check_git(&words, cwd, policy)
                .or_else(|| check_secrets(&words, cwd, &deny, policy))
                .or_else(|| check_mutation(&words, cwd, policy))
        })
}

/// One git command line, split into what the guard decides on.
struct GitCall<'a> {
    /// The folder git acts on: the cwd, then each `-C` in turn.
    target: PathBuf,
    /// Global options other than `-C`, such as `-c`, `--git-dir` or `--work-tree`.
    options: Vec<&'a str>,
    sub: &'a str,
    args: &'a [String],
}

impl GitCall<'_> {
    /// Whether git acts on the docs repo. `--git-dir` and `--work-tree` point it elsewhere, so
    /// a command with either never counts.
    fn in_docs(&self, policy: &GuardPolicy) -> bool {
        let redirected = self.options.iter().any(|option| option.starts_with("--git-dir") || option.starts_with("--work-tree"));
        !redirected && self.target.starts_with(&policy.docs)
    }
}

/// Global git options whose value is the next word.
const GIT_VALUE_OPTIONS: &[&str] = &["-c", "--git-dir", "--work-tree", "--namespace", "--config-env"];

/// Parses `words` as a git command, or `None` if it isn't one.
fn parse_git<'a>(words: &'a [String], cwd: &Path) -> Option<GitCall<'a>> {
    let program = words.first()?;
    if program != "git" && !program.ends_with("/git") {
        return None;
    }

    let mut target = cwd.to_path_buf();
    let mut options = Vec::new();
    let mut index = 1;
    while let Some(word) = words.get(index).filter(|word| word.starts_with('-')) {
        if word == "-C" {
            target = resolve(&target, Path::new(words.get(index + 1)?));
            index += 2;
        } else {
            options.push(word.as_str());
            index += if GIT_VALUE_OPTIONS.contains(&word.as_str()) { 2 } else { 1 };
        }
    }
    Some(GitCall { target, options, sub: words.get(index)?.as_str(), args: &words[index + 1..] })
}

fn check_git(words: &[String], cwd: &Path, policy: &GuardPolicy) -> Option<String> {
    let call = parse_git(words, cwd)?;
    let (sub, args) = (call.sub, call.args);

    if call.in_docs(policy) {
        let policy_path = policy.workspace.join(POLICY_FILE);
        return docs_git_refused(sub, args).then(|| match sub {
            "fetch" => format!(
                "git fetch is blocked: fetch the docs repo with `aiwf docs fetch {}`.",
                policy_path.display()
            ),
            "pull" => format!(
                "git pull is blocked: pull the docs repo's current branch with `aiwf docs pull {}`.",
                policy_path.display()
            ),
            "push" => format!(
                "git push is blocked: push the docs repo's current branch with `aiwf docs push {}`.",
                policy_path.display()
            ),
            _ => format!(
                "git {sub} is blocked: in the docs repo the agent may only branch (including safe `-d`), \
                 stage, commit, merge and stash (without dropping), besides read-only git. Ask the engineer to run it."
            ),
        });
    }
    read_only_refused(sub, args)
        .then(|| format!("git {sub} is blocked: the agent is read-only in this workspace. Ask the engineer to run it."))
}

/// Whether `git <sub> <args>` changes anything, in a repo the agent may only read.
fn read_only_refused(sub: &str, args: &[String]) -> bool {
    let has = |list: &[&str], arg: &String| list.contains(&arg.as_str());
    !READ_ONLY_GIT.contains(&sub)
        || (sub == "branch" && branch_writes(args))
        || (sub == "remote" && args.first().is_some_and(|arg| !has(REMOTE_READ_ARGS, arg)))
        || (sub == "config" && !args.iter().any(|arg| has(CONFIG_READ_FLAGS, arg)))
}

/// Whether `arg` matches a flag in `refused`, including clustered short flags (e.g. `-df` for `-f`).
fn has_refused_flag(arg: &str, refused: &[&str]) -> bool {
    let head = arg.split('=').next().unwrap_or(arg);
    if refused.contains(&head) {
        return true;
    }
    if let Some(cluster) = head.strip_prefix('-').filter(|rest| !rest.is_empty() && !rest.starts_with('-')) {
        return cluster
            .chars()
            .any(|ch| refused.iter().any(|flag| flag.len() == 2 && flag.starts_with('-') && flag.ends_with(ch)));
    }
    false
}

/// Whether `git <sub> <args>` is refused in the docs repo. Staging, committing, switching,
/// creating/safe-deleting merged branches, merging and non-destructive stashing are allowed;
/// anything that discards work, rewrites history or talks to a remote is not.
fn docs_git_refused(sub: &str, args: &[String]) -> bool {
    match sub {
        "switch" => args.iter().any(|arg| has_refused_flag(arg, SWITCH_DISCARD_FLAGS)),
        "branch" => args.iter().any(|arg| has_refused_flag(arg, DOCS_BRANCH_REFUSED_FLAGS)),
        "stash" => args
            .iter()
            .find(|arg| !arg.starts_with('-'))
            .is_some_and(|action| STASH_REFUSED_ACTIONS.contains(&action.as_str())),
        _ if DOCS_GIT.contains(&sub) => false,
        _ => read_only_refused(sub, args),
    }
}

/// Whether `git branch <args>` could change a branch: a write flag, or a bare argument (a new
/// branch name) outside list mode.
fn branch_writes(args: &[String]) -> bool {
    let flag = |arg: &String| arg.split('=').next().unwrap_or(arg).to_owned();
    let listing = args.iter().any(|arg| BRANCH_LIST_FLAGS.contains(&flag(arg).as_str()));
    args.iter().any(|arg| BRANCH_WRITE_FLAGS.contains(&arg.as_str()) || (!listing && !arg.starts_with('-')))
}

/// Compiles the policy's `deny` patterns. A pattern without a folder (`*.pem`) matches at any
/// depth; `*` never crosses a `/`.
fn deny_globs(policy: &GuardPolicy) -> Vec<GlobMatcher> {
    policy
        .deny
        .iter()
        .filter_map(|pattern| {
            let pattern = if pattern.contains('/') { pattern.clone() } else { format!("**/{pattern}") };
            GlobBuilder::new(&pattern).literal_separator(true).build().ok()
        })
        .map(|glob| glob.compile_matcher())
        .collect()
}

/// Whether a `deny` pattern matches `path`, taken relative to the workspace when it's inside it.
fn denied(path: &Path, deny: &[GlobMatcher], policy: &GuardPolicy) -> bool {
    let relative = path.strip_prefix(&policy.workspace).unwrap_or(path);
    deny.iter().any(|glob| glob.is_match(relative))
}

fn check_secrets(words: &[String], cwd: &Path, deny: &[GlobMatcher], policy: &GuardPolicy) -> Option<String> {
    words.iter().enumerate().find_map(|(index, word)| {
        let path = Path::new(word.trim_start_matches(['<', '>']));
        path.file_name()?;
        // The program and its flags aren't files in `cwd`: they're matched as written, or every
        // command run inside a denied folder would be refused.
        let path = if index == 0 || word.starts_with('-') { path.to_path_buf() } else { resolve(cwd, path) };
        denied(&path, deny, policy).then(|| {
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

/// `aiwf issue` subcommands that only read the tracker.
const TRACKER_READS: &[&str] = &["show", "list"];
/// aiwf subcommands that only read, or (sync) refresh the workspace.
const AIWF_APPROVED: &[&str] = &["validate", "hash", "citations", "drift", "sync"];
/// codegraph subcommands that only query the index.
const CODEGRAPH_APPROVED: &[&str] = &["explore", "node", "callers", "impact"];
/// git arguments that write a file or run another program, which an approved git call can't use.
const GIT_RISKY_ARGS: &[&str] = &["--output", "-O", "--open-files-in-pager", "--ext-diff", "--textconv"];

/// Whether `command` (already past [`check_command`]) is made only of workflow commands joined by
/// `&&`, with nothing that could substitute, redirect or start another program.
fn approves(command: &str, cwd: &Path, policy: &GuardPolicy) -> bool {
    plain_segments(command).is_some_and(|segments| {
        segments.iter().all(|segment| plain_words(segment).is_some_and(|words| approved(&words, cwd, policy)))
    })
}

/// Whether one simple command is a workflow command.
fn approved(words: &[String], cwd: &Path, policy: &GuardPolicy) -> bool {
    let Some((program, args)) = words.split_first() else { return false };
    let sub = args.first().map(String::as_str);
    match program.as_str() {
        "aiwf" => match sub {
            Some(sub) if AIWF_APPROVED.contains(&sub) => true,
            // Tracker writes are seen by the client: only reads are approved, whatever the
            // backend. `jira` is the older name of `issue`.
            Some("issue" | "jira") => {
                first_operand(&args[1..], &["--docs"]).is_some_and(|action| TRACKER_READS.contains(&action))
            }
            Some("docs") => {
                args.len() == 3
                    && auto_approved_docs_subcommands(policy.docs_store).contains(&args[1].as_str())
                    && args[2] == policy.workspace.join(POLICY_FILE).display().to_string()
            }
            _ => false,
        },
        "codegraph" => sub.is_some_and(|sub| CODEGRAPH_APPROVED.contains(&sub)),
        // check_command already refused every git write but the docs repo's own.
        "git" => parse_git(words, cwd).is_some_and(|call| {
            call.options.is_empty()
                && !call.args.iter().any(|arg| GIT_RISKY_ARGS.iter().any(|risky| arg.starts_with(risky)))
        }),
        _ => false,
    }
}

/// The first argument that isn't a flag, skipping the values of `value_flags`.
fn first_operand<'a>(args: &'a [String], value_flags: &[&str]) -> Option<&'a str> {
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        if value_flags.contains(&arg.as_str()) {
            args.next();
        } else if !arg.starts_with('-') {
            return Some(arg);
        }
    }
    None
}

/// Splits `command` at `&&`, or `None` if, outside quotes, it holds anything else a shell acts
/// on: `;`, `|`, `&`, redirects, subshells, substitutions, escapes, a newline or an open quote.
/// Inside double quotes `$`, backticks and `\` still act, so they count too.
fn plain_segments(command: &str) -> Option<Vec<&str>> {
    let mut segments = Vec::new();
    let (mut start, mut quote) = (0, None);
    let mut chars = command.char_indices().peekable();
    while let Some((index, char)) = chars.next() {
        match (quote, char) {
            (Some(open), _) if char == open => quote = None,
            (Some('"'), '$' | '`' | '\\') => return None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(char),
            (None, '&') if chars.peek().is_some_and(|(_, next)| *next == '&') => {
                chars.next();
                segments.push(&command[start..index]);
                start = index + 2;
            }
            (None, '$' | '`' | '\\' | '>' | '<' | '(' | ')' | '|' | ';' | '&' | '\n') => return None,
            (None, _) => {}
        }
    }
    segments.push(&command[start..]);
    quote.is_none().then_some(segments)
}

/// The words of one simple command as the shell sees them: quotes removed and quoted and
/// unquoted parts joined (`--format="%h %s"` is one word). Only for text [`plain_segments`]
/// accepted, where quotes are balanced and nothing expands. `None` if it's empty or starts with
/// a `VAR=value` assignment.
fn plain_words(segment: &str) -> Option<Vec<String>> {
    let (mut words, mut word, mut in_word, mut quote) = (Vec::new(), String::new(), false, None);
    for char in segment.chars() {
        match (quote, char) {
            (Some(open), _) if char == open => quote = None,
            (Some(_), _) => word.push(char),
            (None, '"' | '\'') => (quote, in_word) = (Some(char), true),
            (None, _) if char.is_whitespace() => {
                if std::mem::take(&mut in_word) {
                    words.push(std::mem::take(&mut word));
                }
            }
            (None, _) => {
                word.push(char);
                in_word = true;
            }
        }
    }
    if in_word {
        words.push(word);
    }
    let assignment = words.first().is_some_and(|word| ASSIGNMENT.is_match(word));
    (!words.is_empty() && !assignment).then_some(words)
}

/// Resolves a file tool's path against the agent's `cwd`, expanding a leading `~`.
fn resolve_home(cwd: &Path, raw_path: &str) -> PathBuf {
    if raw_path.starts_with('~') { expand_home(raw_path) } else { resolve(cwd, Path::new(raw_path)) }
}

/// Checks whether reading `raw_path` from `cwd` is blocked by `policy.deny` or private home paths.
pub fn check_read_path(raw_path: &str, cwd: &Path, policy: &GuardPolicy) -> Option<String> {
    let target = resolve_home(cwd, raw_path);
    for private in PRIVATE_HOME_PATHS {
        let dir = expand_home(private);
        if target.starts_with(&dir) {
            return Some(format!("'{raw_path}' is inside private path {private}, which stays out of the agent's context."));
        }
    }
    if denied(&target, &deny_globs(policy), policy) {
        return Some(format!(
            "'{raw_path}' matches a protected path ({}). Secrets and dumps stay out of the agent's context.",
            policy.deny.join(", ")
        ));
    }
    None
}

/// Checks whether writing or editing `raw_path` from `cwd` is blocked (code repos except
/// `.codegraph/`, protected workspace/docs files, or paths outside workspace and docs).
pub fn check_write_path(raw_path: &str, cwd: &Path, policy: &GuardPolicy) -> Option<String> {
    let target = resolve_home(cwd, raw_path);

    for repo in &policy.code_repos {
        if target.starts_with(repo) {
            let writable = WRITABLE_IN_REPO.iter().any(|allowed| target.starts_with(repo.join(allowed)));
            if !writable {
                let repo_name = repo.file_name().and_then(|n| n.to_str()).unwrap_or_default();
                return Some(format!("'{raw_path}' is inside the read-only code repo {repo_name}."));
            }
        }
    }

    let protected_exact = [
        policy.workspace.join(".aiwf/guard.json"),
        policy.workspace.join(".aiwf/state.json"),
        policy.workspace.join(".aiwf/skills.json"),
        policy.workspace.join("CLAUDE.md"),
        policy.workspace.join("GEMINI.md"),
        policy.workspace.join("AGENTS.md"),
        policy.docs.join(CONFIG_FILE),
        policy.docs.join(".git/config"),
    ];
    for protected in &protected_exact {
        if target == *protected {
            return Some(format!("'{raw_path}' is managed by aiwf and write-locked."));
        }
    }

    let protected_dirs = [
        policy.workspace.join(".aiwf/reference"),
        policy.workspace.join(".claude"),
        policy.workspace.join(".gemini"),
        policy.workspace.join(".agents"),
        policy.docs.join(".git/hooks"),
        // A remote docs store's sync state and approved snapshots: written only by `aiwf docs`.
        policy.docs.join(crate::docs_store::META_DIR),
    ];
    for dir in &protected_dirs {
        if target.starts_with(dir) {
            return Some(format!("'{raw_path}' is inside a folder managed by aiwf and write-locked."));
        }
    }

    if !target.starts_with(&policy.docs) && !target.starts_with(&policy.workspace) {
        return Some(format!(
            "'{raw_path}' is outside the docs repo ({}) and workspace ({}).",
            policy.docs.display(),
            policy.workspace.display()
        ));
    }

    None
}

/// Protocol spoken by the calling agent's pre-tool hook.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookProtocol {
    ClaudeCode,
    GeminiCli,
    Antigravity,
}

/// Complete response from `aiwf guard` for any supported agent hook protocol.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookResponse {
    pub exit_code: u8,
    pub stdout: Option<String>,
    pub stderr: Option<String>,
}

/// Evaluates a pre-tool hook JSON payload from Claude Code (`PreToolUse`), Gemini CLI
/// (`BeforeTool`) or Antigravity (`PreToolUse` in `.agents/hooks.json`).
pub fn evaluate_hook_json(stdin: &str, policy: &GuardPolicy, fallback_cwd: &Path) -> HookResponse {
    let value: Value = match serde_json::from_str(stdin) {
        Ok(value) => value,
        Err(error) => {
            return HookResponse {
                exit_code: 2,
                stdout: None,
                stderr: Some(format!("workspace guard: unexpected hook input ({error})")),
            };
        }
    };

    let protocol = if value.get("toolCall").is_some() || value.get("hookEventName").is_some() {
        HookProtocol::Antigravity
    } else if value.get("hook_event_name").and_then(Value::as_str) == Some("BeforeTool") {
        HookProtocol::GeminiCli
    } else {
        HookProtocol::ClaudeCode
    };

    let cwd = value
        .get("cwd")
        .and_then(Value::as_str)
        .map(PathBuf::from)
        .unwrap_or_else(|| fallback_cwd.to_path_buf());

    let verdict = match protocol {
        HookProtocol::ClaudeCode => {
            let tool = value.get("tool_name").and_then(Value::as_str);
            let cmd = value.pointer("/tool_input/command").and_then(Value::as_str);
            match (tool, cmd) {
                (Some("Bash"), Some(command)) => judge(command, &cwd, policy),
                _ => Verdict::Defer,
            }
        }
        HookProtocol::GeminiCli => {
            let tool = value.get("tool_name").and_then(Value::as_str);
            let input = value.get("tool_input");
            match tool {
                Some("run_shell_command") => match input.and_then(|v| v.get("command")).and_then(Value::as_str) {
                    Some(command) => judge(command, &cwd, policy),
                    None => Verdict::Defer,
                },
                Some("write_file" | "replace") => judge_file_write(
                    input.and_then(|v| v.get("file_path").or_else(|| v.get("path"))).and_then(Value::as_str),
                    &cwd,
                    policy,
                ),
                Some("read_file") => judge_file_read(
                    input.and_then(|v| v.get("file_path").or_else(|| v.get("path"))).and_then(Value::as_str),
                    &cwd,
                    policy,
                ),
                _ => Verdict::Defer,
            }
        }
        HookProtocol::Antigravity => {
            let tool = value.pointer("/toolCall/name").and_then(Value::as_str);
            let args = value.pointer("/toolCall/args");
            match tool {
                Some("run_command") => match args.and_then(|v| v.get("CommandLine")).and_then(Value::as_str) {
                    Some(command) => judge(command, &cwd, policy),
                    None => Verdict::Defer,
                },
                Some("write_file" | "edit_file") => judge_file_write(
                    args.and_then(|v| v.get("Path")).and_then(Value::as_str),
                    &cwd,
                    policy,
                ),
                Some("read_file") => judge_file_read(
                    args.and_then(|v| v.get("Path")).and_then(Value::as_str),
                    &cwd,
                    policy,
                ),
                _ => Verdict::Defer,
            }
        }
    };

    format_hook_response(protocol, verdict)
}

fn judge_file_read(path: Option<&str>, cwd: &Path, policy: &GuardPolicy) -> Verdict {
    let Some(path) = path else { return Verdict::Defer };
    match check_read_path(path, cwd, policy) {
        Some(reason) => Verdict::Block(reason),
        None => Verdict::Approve,
    }
}

fn judge_file_write(path: Option<&str>, cwd: &Path, policy: &GuardPolicy) -> Verdict {
    let Some(path) = path else { return Verdict::Defer };
    if let Some(reason) = check_write_path(path, cwd, policy) {
        return Verdict::Block(reason);
    }
    let resolved = resolve_home(cwd, path);
    if resolved.starts_with(&policy.docs) || resolved == policy.workspace.join(crate::docs::PR_DRAFT_FILE) {
        Verdict::Approve
    } else {
        Verdict::Defer
    }
}

fn format_hook_response(protocol: HookProtocol, verdict: Verdict) -> HookResponse {
    match (protocol, verdict) {
        (HookProtocol::ClaudeCode, Verdict::Block(reason)) => {
            HookResponse { exit_code: 2, stdout: None, stderr: Some(reason) }
        }
        (HookProtocol::ClaudeCode, Verdict::Approve) => HookResponse {
            exit_code: 0,
            stdout: Some(
                json!({
                    "hookSpecificOutput": {
                        "hookEventName": "PreToolUse",
                        "permissionDecision": "allow",
                        "permissionDecisionReason": "aiwf workflow command",
                    }
                })
                .to_string(),
            ),
            stderr: None,
        },
        (HookProtocol::ClaudeCode, Verdict::Defer) => HookResponse { exit_code: 0, stdout: None, stderr: None },

        (HookProtocol::GeminiCli, Verdict::Block(reason)) => HookResponse {
            exit_code: 0,
            stdout: Some(json!({ "decision": "deny", "reason": reason }).to_string()),
            stderr: None,
        },
        (HookProtocol::GeminiCli, Verdict::Approve) => HookResponse {
            exit_code: 0,
            stdout: Some(json!({ "decision": "allow" }).to_string()),
            stderr: None,
        },
        (HookProtocol::GeminiCli, Verdict::Defer) => {
            HookResponse { exit_code: 0, stdout: Some("{}".to_owned()), stderr: None }
        }

        (HookProtocol::Antigravity, Verdict::Block(reason)) => HookResponse {
            exit_code: 0,
            stdout: Some(json!({ "decision": "deny", "reason": reason }).to_string()),
            stderr: None,
        },
        (HookProtocol::Antigravity, Verdict::Approve) => HookResponse {
            exit_code: 0,
            stdout: Some(json!({ "decision": "allow", "reason": "aiwf workflow command" }).to_string()),
            stderr: None,
        },
        (HookProtocol::Antigravity, Verdict::Defer) => HookResponse {
            exit_code: 0,
            stdout: Some(json!({ "decision": "ask" }).to_string()),
            stderr: None,
        },
    }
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

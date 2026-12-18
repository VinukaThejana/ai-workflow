//! `aiwf repo add`: safely adds a repo to a project's `aiwf.yaml` (and optionally to existing
//! layers) without touching any security-critical setting (`sandbox`, `deny`, `workspace`, `tracker`,
//! the legacy `jira`, `docs`), validates the result, and syncs the workspace so the new clone is immediately usable.

use crate::config::{CONFIG_FILE, load_workflow_config};
use crate::docs::{GhRunner, run_gh};
use crate::frontmatter::parse_yaml;
use crate::git::{first_line, git_no_hooks};
use crate::schema::{BranchName, RemoteUrl, RepoName, Slug, Text, UserConfig, WorkflowConfig};
use crate::sync::{IndexMode, RepoResult, sync_workspace};
use anyhow::{Context, Result, bail};
use std::path::{Path, PathBuf};

/// GitHub repository visibility for `aiwf repo create`. Defaults to [`Visibility::Private`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Visibility {
    #[default]
    Private,
    Internal,
    Public,
}

impl Visibility {
    fn gh_flag(self) -> &'static str {
        match self {
            Self::Private => "--private",
            Self::Internal => "--internal",
            Self::Public => "--public",
        }
    }
}

/// Inputs to [`create_repo`].
#[derive(Debug, Clone)]
pub struct CreateRepoRequest {
    /// GitHub `<owner>/<repo>` slug, e.g. `Edine-Services/ting-payments`.
    pub slug: String,
    /// Repository visibility on GitHub (defaults to private).
    pub visibility: Visibility,
    /// Optional GitHub repository description.
    pub description: Option<String>,
    /// Optional workspace folder name; defaults to the repo part of `slug`.
    pub name: Option<String>,
    /// Optional base branch; defaults to GitHub's created default branch (usually `main`). If a
    /// different branch name is given, it's created from the initial commit on GitHub.
    pub branch: Option<String>,
    /// Main language (shown to the agent). Defaults to `"unknown"` when omitted.
    pub language: Option<String>,
    /// Optional role (e.g. `backend`, `mobile`, `library`).
    pub role: Option<String>,
    /// Existing layer ids in `aiwf.yaml` whose `repos:` list should include this repo.
    pub layers: Vec<String>,
    /// Skip `aiwf sync` after creating the repo and updating `aiwf.yaml`.
    pub no_sync: bool,
}

/// Validates a GitHub `<owner>/<repo>` slug, rejecting leading `-`, `..`, extra slashes or
/// whitespace so nothing can be read as a CLI option or path traversal.
pub fn parse_github_slug(raw: &str) -> Result<(String, String)> {
    let trimmed = raw.trim();
    let Some((owner, repo)) = trimmed.split_once('/') else {
        bail!("expected a GitHub `<owner>/<repo>` slug like `org/payments` (got {raw:?})");
    };
    let valid_part = |part: &str| {
        !part.is_empty()
            && !part.starts_with('-')
            && !part.contains("..")
            && part != "."
            && part.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    if !valid_part(owner) || !valid_part(repo) || repo.ends_with(".git") {
        bail!("invalid GitHub `<owner>/<repo>` slug {raw:?} (omit `.git` and use plain owner/repo)");
    }
    Ok((owner.to_owned(), repo.to_owned()))
}

/// Inputs to [`add_repo`].
#[derive(Debug, Clone)]
pub struct AddRepoRequest {
    /// SSH URL, HTTPS URL, local path, or GitHub `owner/repo` shorthand.
    pub remote: String,
    /// Optional workspace folder name; derived from the remote when omitted.
    pub name: Option<String>,
    /// Optional base branch; auto-detected from the remote's `HEAD` when omitted.
    pub branch: Option<String>,
    /// Main language (shown to the agent). Defaults to `"unknown"` when omitted.
    pub language: Option<String>,
    /// Optional role (e.g. `backend`, `mobile`, `library`).
    pub role: Option<String>,
    /// Existing layer ids in `aiwf.yaml` whose `repos:` list should include this repo.
    pub layers: Vec<String>,
    /// Skip `aiwf sync` after updating `aiwf.yaml`.
    pub no_sync: bool,
}

/// Summary of what [`add_repo`] changed and synced.
#[derive(Debug, Clone)]
pub struct AddRepoOutcome {
    pub name: String,
    pub remote: String,
    pub base_branch: String,
    pub language: String,
    pub role: Option<String>,
    pub layers: Vec<String>,
    pub workspace: Option<PathBuf>,
    pub sync_results: Vec<RepoResult>,
}

/// Expands `owner/repo` shorthand to `git@github.com:owner/repo.git`; leaves full URLs and local
/// paths unchanged. Rejects leading `-` or whitespace via [`RemoteUrl`].
pub fn normalize_remote(raw: &str) -> Result<RemoteUrl> {
    let trimmed = raw.trim();
    let expanded = if is_github_shorthand(trimmed) {
        format!("git@github.com:{trimmed}.git")
    } else {
        trimmed.to_owned()
    };
    RemoteUrl::try_from(expanded).map_err(|error| anyhow::anyhow!("remote {error}"))
}

fn is_github_shorthand(value: &str) -> bool {
    if value.contains("://") || value.contains(':') || value.starts_with('/') || value.starts_with('.') || value.starts_with('~') {
        return false;
    }
    let Some((owner, repo)) = value.split_once('/') else { return false };
    !owner.is_empty()
        && !repo.is_empty()
        && !repo.contains('/')
        && !value.ends_with(".git")
        && owner.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        && repo.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// Derives a workspace folder name from a remote URL or path, stripping trailing `/` and `.git`.
pub fn derive_repo_name(remote: &str) -> Result<RepoName> {
    let stripped = remote.trim_end_matches('/');
    let segment = stripped.rsplit(['/', ':']).next().unwrap_or(stripped);
    let name = segment.strip_suffix(".git").unwrap_or(segment);
    RepoName::try_from(name.to_owned())
        .map_err(|error| anyhow::anyhow!("can't derive a valid repo name from '{remote}' ({error}); pass --name"))
}

/// Probes `resolved_url` (after applying personal `remoteRewrites`) to verify reachability and
/// either confirm `requested_branch` or auto-detect the remote's default `HEAD` branch.
pub fn resolve_remote_branch(resolved_url: &str, requested_branch: Option<&str>) -> Result<BranchName> {
    if let Some(branch) = requested_branch {
        let branch = BranchName::try_from(branch.to_owned()).map_err(|error| anyhow::anyhow!("branch {error}"))?;
        let probe = git_no_hooks(&["ls-remote", "--exit-code", "--heads", "--end-of-options", resolved_url, &branch], None);
        if !probe.ok {
            if probe.err.is_empty() {
                bail!("branch '{branch}' was not found on {resolved_url}");
            }
            bail!("can't reach {resolved_url}: {}", first_line(&probe.err));
        }
        return Ok(branch);
    }

    let probe = git_no_hooks(&["ls-remote", "--symref", "--end-of-options", resolved_url, "HEAD"], None);
    if !probe.ok {
        bail!("can't reach {resolved_url}: {}", first_line(&probe.err));
    }
    let (branch, _) = parse_symref_head(&probe.out, resolved_url)?;
    Ok(branch)
}

fn probe_default_head(resolved_url: &str) -> Result<(BranchName, String)> {
    let probe = git_no_hooks(&["ls-remote", "--symref", "--end-of-options", resolved_url, "HEAD"], None);
    if !probe.ok {
        bail!("can't reach {resolved_url}: {}", first_line(&probe.err));
    }
    parse_symref_head(&probe.out, resolved_url)
}

fn parse_symref_head(output: &str, resolved_url: &str) -> Result<(BranchName, String)> {
    let mut branch = None;
    let mut sha = None;
    for line in output.lines() {
        if let Some(rest) = line.strip_prefix("ref: refs/heads/") {
            if let Some(name) = rest.split_whitespace().next() {
                branch = Some(name.to_owned());
            }
        } else if let Some((oid, refname)) = line.split_once('\t')
            && refname.trim() == "HEAD"
        {
            sha = Some(oid.trim().to_owned());
        }
    }
    let detected = branch
        .ok_or_else(|| anyhow::anyhow!("couldn't detect the default branch of {resolved_url}; pass --branch <name>"))?;
    let branch = BranchName::try_from(detected).map_err(|error| anyhow::anyhow!("detected branch {error}"))?;
    let sha = sha.ok_or_else(|| anyhow::anyhow!("couldn't read HEAD commit SHA from {resolved_url}"))?;
    Ok((branch, sha))
}

/// Creates a new GitHub repository with `gh repo create`, records it in `<docs>/aiwf.yaml`
/// (preserving comments and never altering security fields), validates the config, and optionally
/// syncs the workspace so the new clone is immediately usable.
pub fn create_repo(
    docs: &Path,
    user: &UserConfig,
    request: &CreateRepoRequest,
    indexer: &dyn Fn(&Path, IndexMode) -> Option<String>,
) -> Result<AddRepoOutcome> {
    create_repo_with(docs, user, request, &run_gh, indexer)
}

/// Testable core of [`create_repo`].
pub fn create_repo_with(
    docs: &Path,
    user: &UserConfig,
    request: &CreateRepoRequest,
    gh: &GhRunner<'_>,
    indexer: &dyn Fn(&Path, IndexMode) -> Option<String>,
) -> Result<AddRepoOutcome> {
    let config = load_workflow_config(docs).map_err(|issue| anyhow::anyhow!("{issue}"))?;
    let (owner, repo) = parse_github_slug(&request.slug)?;
    let full_slug = format!("{owner}/{repo}");
    let remote = RemoteUrl::try_from(format!("git@github.com:{full_slug}.git"))
        .map_err(|error| anyhow::anyhow!("remote {error}"))?;
    let name = match &request.name {
        Some(custom) => RepoName::try_from(custom.clone()).map_err(|error| anyhow::anyhow!("name {error}"))?,
        None => RepoName::try_from(repo.clone()).map_err(|error| anyhow::anyhow!("name {error}"))?,
    };
    let requested_branch = request
        .branch
        .as_ref()
        .map(|value| BranchName::try_from(value.clone()).map_err(|error| anyhow::anyhow!("branch {error}")))
        .transpose()?;
    let language = Text::try_from(request.language.clone().unwrap_or_else(|| "unknown".to_owned()))
        .map_err(|error| anyhow::anyhow!("language {error}"))?;
    let role = request
        .role
        .as_ref()
        .map(|value| Text::try_from(value.clone()).map_err(|error| anyhow::anyhow!("role {error}")))
        .transpose()?;
    if let Some(desc) = &request.description
        && (desc.contains('\n') || desc.contains('\r'))
    {
        bail!("description must be a single line");
    }

    // Validate aiwf.yaml preconditions BEFORE creating anything on GitHub.
    if config.repos.iter().any(|existing| existing.name == name) {
        bail!("repo '{name}' is already in {CONFIG_FILE}");
    }
    if config.repos.iter().any(|existing| existing.remote == remote) {
        bail!("remote '{remote}' is already in {CONFIG_FILE}");
    }
    let validated_layers = validate_layers(&config, &request.layers)?;

    let auth = gh(&["auth", "status"], docs, None);
    if auth.not_found {
        bail!("`gh` (GitHub CLI) isn't installed; install `gh` and run `gh auth login` to create repos");
    }
    if !auth.ok {
        bail!("`gh` isn't logged in ({}); run `gh auth login`", first_line(&auth.err));
    }

    let desc_flag = request.description.as_deref().map(|d| format!("--description={d}"));
    let mut create_args = vec!["repo", "create", full_slug.as_str(), request.visibility.gh_flag(), "--add-readme"];
    if let Some(flag) = &desc_flag {
        create_args.push(flag.as_str());
    }
    let created = gh(&create_args, docs, None);
    if !created.ok {
        let lower = created.err.to_lowercase();
        let hint = if lower.contains("already exists") {
            format!(" (use `aiwf repo add --docs {} {full_slug}` to add an existing repo)", docs.display())
        } else {
            String::new()
        };
        bail!("gh repo create {full_slug} failed: {}{hint}", first_line(&created.err));
    }

    let resolved_url = user.resolve_remote(&remote);
    let (default_branch, head_sha) = probe_default_head(&resolved_url)?;
    let base_branch = match requested_branch {
        Some(target) if target != default_branch => {
            let api_path = format!("repos/{full_slug}/git/refs");
            let ref_field = format!("ref=refs/heads/{target}");
            let sha_field = format!("sha={head_sha}");
            let branched = gh(&["api", &api_path, "-f", &ref_field, "-f", &sha_field], docs, None);
            if !branched.ok {
                bail!(
                    "created {full_slug} on GitHub, but failed to create branch '{target}': {}",
                    first_line(&branched.err)
                );
            }
            target
        }
        Some(target) => target,
        None => default_branch,
    };

    write_and_sync_added_repo(
        docs,
        &config,
        user,
        &name,
        &remote,
        &base_branch,
        &language,
        role,
        validated_layers,
        request.no_sync,
        indexer,
    )
}

/// Adds a repo to `<docs>/aiwf.yaml` (preserving comments and never altering security fields),
/// validates the updated config, and optionally syncs the workspace.
pub fn add_repo(
    docs: &Path,
    user: &UserConfig,
    request: &AddRepoRequest,
    indexer: &dyn Fn(&Path, IndexMode) -> Option<String>,
) -> Result<AddRepoOutcome> {
    let config = load_workflow_config(docs).map_err(|issue| anyhow::anyhow!("{issue}"))?;
    let remote = normalize_remote(&request.remote)?;
    let name = match &request.name {
        Some(custom) => RepoName::try_from(custom.clone()).map_err(|error| anyhow::anyhow!("name {error}"))?,
        None => derive_repo_name(&remote)?,
    };
    let language = Text::try_from(request.language.clone().unwrap_or_else(|| "unknown".to_owned()))
        .map_err(|error| anyhow::anyhow!("language {error}"))?;
    let role = request
        .role
        .as_ref()
        .map(|value| Text::try_from(value.clone()).map_err(|error| anyhow::anyhow!("role {error}")))
        .transpose()?;

    if config.repos.iter().any(|existing| existing.name == name) {
        bail!("repo '{name}' is already in {CONFIG_FILE}");
    }
    if config.repos.iter().any(|existing| existing.remote == remote) {
        bail!("remote '{remote}' is already in {CONFIG_FILE}");
    }

    let validated_layers = validate_layers(&config, &request.layers)?;

    let resolved_url = user.resolve_remote(&remote);
    let base_branch = resolve_remote_branch(&resolved_url, request.branch.as_deref())?;

    write_and_sync_added_repo(
        docs,
        &config,
        user,
        &name,
        &remote,
        &base_branch,
        &language,
        role,
        validated_layers,
        request.no_sync,
        indexer,
    )
}

fn validate_layers(config: &WorkflowConfig, layers: &[String]) -> Result<Vec<Slug>> {
    let mut validated = Vec::new();
    for layer_id in layers {
        let slug = Slug::try_from(layer_id.clone()).map_err(|error| anyhow::anyhow!("layer {error}"))?;
        if !config.layers.iter().any(|layer| layer.id == slug) {
            let known: Vec<&str> = config.layers.iter().map(|layer| &*layer.id).collect();
            bail!("unknown layer '{layer_id}' in {CONFIG_FILE} (known layers: {})", known.join(", "));
        }
        if !validated.contains(&slug) {
            validated.push(slug);
        }
    }
    Ok(validated)
}

#[allow(clippy::too_many_arguments)]
fn write_and_sync_added_repo(
    docs: &Path,
    config: &WorkflowConfig,
    user: &UserConfig,
    name: &RepoName,
    remote: &RemoteUrl,
    base_branch: &BranchName,
    language: &Text,
    role: Option<Text>,
    validated_layers: Vec<Slug>,
    no_sync: bool,
    indexer: &dyn Fn(&Path, IndexMode) -> Option<String>,
) -> Result<AddRepoOutcome> {
    let config_path = docs.join(CONFIG_FILE);
    let original = std::fs::read_to_string(&config_path)
        .with_context(|| format!("can't read {}", config_path.display()))?;
    let updated_yaml = edit_aiwf_yaml(
        &original,
        name,
        remote,
        base_branch,
        language,
        role.as_deref(),
        &validated_layers,
    )?;

    // Verify the edited YAML parses cleanly AND that no security-critical field changed.
    let updated_config: WorkflowConfig = parse_yaml(&updated_yaml)
        .map_err(|error| anyhow::anyhow!("edited {CONFIG_FILE} failed validation: {error}"))?;
    verify_security_invariants(config, &updated_config, name, &validated_layers)?;

    std::fs::write(&config_path, &updated_yaml)
        .with_context(|| format!("can't write {}", config_path.display()))?;

    let (workspace, sync_results) = if no_sync {
        (None, Vec::new())
    } else {
        let (ws, results) = sync_workspace(&updated_config, user, docs, indexer)?;
        (Some(ws), results)
    };

    Ok(AddRepoOutcome {
        name: name.to_string(),
        remote: remote.to_string(),
        base_branch: base_branch.to_string(),
        language: language.to_string(),
        role: role.map(String::from),
        layers: validated_layers.into_iter().map(String::from).collect(),
        workspace,
        sync_results,
    })
}

/// Guarantees that editing `aiwf.yaml` touched only `repos:` and the requested `layers[].repos`.
fn verify_security_invariants(
    before: &WorkflowConfig,
    after: &WorkflowConfig,
    added_repo: &RepoName,
    updated_layers: &[Slug],
) -> Result<()> {
    if before.aiwf != after.aiwf
        || before.project != after.project
        || before.workspace != after.workspace
        || before.docs != after.docs
        || before.tracker != after.tracker
        || before.jira != after.jira
        || before.sandbox != after.sandbox
        || before.deny != after.deny
    {
        bail!("refusing to write {CONFIG_FILE}: edit unexpectedly altered a non-repo field");
    }
    if after.repos.len() != before.repos.len() + 1 || !after.repos.iter().any(|repo| repo.name == *added_repo) {
        bail!("refusing to write {CONFIG_FILE}: added repo '{added_repo}' wasn't recorded cleanly");
    }
    for layer_id in updated_layers {
        let has_repo = after
            .layers
            .iter()
            .find(|layer| layer.id == *layer_id)
            .is_some_and(|layer| layer.repos.iter().any(|repo| repo == added_repo));
        if !has_repo {
            bail!("refusing to write {CONFIG_FILE}: layer '{layer_id}' wasn't updated with '{added_repo}'");
        }
    }
    Ok(())
}

/// Comment-preserving edit of `aiwf.yaml`: appends the new repo entry to `repos:` and appends its
/// name to each listed layer's `repos:` field.
pub fn edit_aiwf_yaml(
    original: &str,
    name: &str,
    remote: &str,
    base_branch: &str,
    language: &str,
    role: Option<&str>,
    layers: &[Slug],
) -> Result<String> {
    let trailing_newline = original.ends_with('\n');
    let mut lines: Vec<String> = original.lines().map(ToOwned::to_owned).collect();

    insert_repo_entry(&mut lines, name, remote, base_branch, language, role)?;
    for layer_id in layers {
        add_repo_to_layer(&mut lines, layer_id, name)?;
    }

    let mut out = lines.join("\n");
    if trailing_newline || !out.is_empty() {
        out.push('\n');
    }
    Ok(out)
}

fn is_top_level_key(line: &str) -> bool {
    !line.is_empty()
        && !line.starts_with(char::is_whitespace)
        && !line.starts_with('#')
        && !line.starts_with('-')
        && line.contains(':')
}

fn section_range(lines: &[String], key: &str) -> Result<(usize, usize)> {
    let prefix = format!("{key}:");
    let start = lines
        .iter()
        .position(|line| {
            !line.starts_with(char::is_whitespace)
                && line.starts_with(&prefix)
                && line[prefix.len()..].trim_start().pipe(|rest| rest.is_empty() || rest.starts_with('#'))
        })
        .ok_or_else(|| anyhow::anyhow!("couldn't find top-level `{key}:` block in {CONFIG_FILE}"))?;
    let end = lines[start + 1..]
        .iter()
        .position(|line| is_top_level_key(line))
        .map_or(lines.len(), |offset| start + 1 + offset);
    Ok((start, end))
}

trait Pipe: Sized {
    fn pipe<T>(self, f: impl FnOnce(Self) -> T) -> T {
        f(self)
    }
}
impl<T> Pipe for T {}

fn insert_repo_entry(
    lines: &mut Vec<String>,
    name: &str,
    remote: &str,
    base_branch: &str,
    language: &str,
    role: Option<&str>,
) -> Result<()> {
    let (start, end) = section_range(lines, "repos")?;

    // Find the last non-blank, non-comment content line in the `repos:` section so the new item
    // sits directly beneath the existing entries (above any comments belonging to the next block).
    let mut insert_at = start + 1;
    let mut item_indent = "  ".to_owned();
    for (idx, line) in lines.iter().enumerate().take(end).skip(start + 1) {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        insert_at = idx + 1;
        if trimmed.starts_with("- ") {
            let spaces = line.len() - line.trim_start().len();
            item_indent = line[..spaces].to_owned();
        }
    }

    let field_indent = format!("{item_indent}  ");
    let mut entry = vec![
        format!("{item_indent}- name: {}", yaml_scalar(name)),
        format!("{field_indent}remote: {}", yaml_scalar(remote)),
        format!("{field_indent}baseBranch: {}", yaml_scalar(base_branch)),
        format!("{field_indent}language: {}", yaml_scalar(language)),
    ];
    if let Some(role) = role {
        entry.push(format!("{field_indent}role: {}", yaml_scalar(role)));
    }

    lines.splice(insert_at..insert_at, entry);
    Ok(())
}

fn add_repo_to_layer(lines: &mut Vec<String>, layer_id: &str, repo_name: &str) -> Result<()> {
    let (start, end) = section_range(lines, "layers")?;

    // Locate each layer item's start line inside `layers:` (the `- ` lines at the list's indent).
    let list_indent = lines[start + 1..end]
        .iter()
        .find_map(|line| {
            let trimmed = line.trim_start();
            trimmed.starts_with("- ").then(|| line.len() - trimmed.len())
        })
        .ok_or_else(|| anyhow::anyhow!("couldn't locate list items under `layers:` in {CONFIG_FILE}"))?;

    let item_starts: Vec<usize> = (start + 1..end)
        .filter(|&idx| {
            let line = &lines[idx];
            let trimmed = line.trim_start();
            trimmed.starts_with("- ") && (line.len() - trimmed.len()) == list_indent
        })
        .collect();

    for (pos, &item_start) in item_starts.iter().enumerate() {
        let item_end = item_starts.get(pos + 1).copied().unwrap_or(end);
        let matches_id = lines[item_start..item_end].iter().any(|line| line_has_layer_id(line, layer_id));
        if !matches_id {
            continue;
        }

        // Case 1: Flow-style layer line (`- { id: api, ..., repos: [acme-api], ... }`)
        if let Some(line) = lines.get_mut(item_start)
            && line.contains("repos:")
            && line.contains('[')
        {
            append_to_inline_repos(line, repo_name)?;
            return Ok(());
        }

        // Case 2: Block-style layer (`repos: [a, b]` or multiline `repos:\n  - a`)
        for idx in item_start..item_end {
            let trimmed = lines[idx].trim_start();
            if let Some(after) = trimmed.strip_prefix("repos:") {
                let after_code = strip_inline_comment(after).trim();
                if after_code.starts_with('[') {
                    append_to_inline_repos(&mut lines[idx], repo_name)?;
                    return Ok(());
                }
                if after_code.is_empty() {
                    let repos_indent = lines[idx].len() - trimmed.len();
                    let mut last_item = idx;
                    let mut bullet_indent = format!("{}  ", &lines[idx][..repos_indent]);
                    for (sub, sub_line) in lines.iter().enumerate().take(item_end).skip(idx + 1) {
                        let sub_trimmed = sub_line.trim();
                        if sub_trimmed.is_empty() || sub_trimmed.starts_with('#') {
                            continue;
                        }
                        let sub_indent = sub_line.len() - sub_line.trim_start().len();
                        if sub_indent <= repos_indent {
                            break;
                        }
                        if sub_trimmed.starts_with("- ") {
                            bullet_indent = sub_line[..sub_indent].to_owned();
                            last_item = sub;
                        }
                    }
                    lines.insert(last_item + 1, format!("{bullet_indent}- {}", yaml_scalar(repo_name)));
                    return Ok(());
                }
            }
        }
        bail!("couldn't update `repos:` for layer '{layer_id}' in {CONFIG_FILE}");
    }

    bail!("couldn't find layer '{layer_id}' under `layers:` in {CONFIG_FILE}")
}

fn line_has_layer_id(line: &str, layer_id: &str) -> bool {
    let code = strip_inline_comment(line);
    let Some(pos) = code.find("id:") else { return false };
    // Ensure `id:` is a key boundary (start, whitespace, `-`, or `{`).
    if pos > 0 {
        let prev = code.as_bytes()[pos - 1] as char;
        if !matches!(prev, ' ' | '\t' | '-' | '{' | ',') {
            return false;
        }
    }
    let after = code[pos + 3..].trim_start();
    let token = after
        .split([',', '}', ' ', '\t'])
        .next()
        .unwrap_or_default()
        .trim_matches(['"', '\'']);
    token == layer_id
}

fn append_to_inline_repos(line: &mut String, repo_name: &str) -> Result<()> {
    let repos_pos = line
        .find("repos:")
        .ok_or_else(|| anyhow::anyhow!("missing `repos:` on layer line"))?;
    let rel_open = line[repos_pos..]
        .find('[')
        .ok_or_else(|| anyhow::anyhow!("missing `[` in inline `repos:`"))?;
    let open = repos_pos + rel_open;
    let rel_close = line[open..]
        .find(']')
        .ok_or_else(|| anyhow::anyhow!("missing `]` in inline `repos:`"))?;
    let close = open + rel_close;
    let inside = line[open + 1..close].trim();
    let insertion = if inside.is_empty() {
        yaml_scalar(repo_name)
    } else {
        format!(", {}", yaml_scalar(repo_name))
    };
    line.insert_str(close, &insertion);
    Ok(())
}

fn strip_inline_comment(text: &str) -> &str {
    let mut quote = None;
    for (idx, ch) in text.char_indices() {
        match (quote, ch) {
            (Some(open), c) if c == open => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(ch),
            (None, '#') => return &text[..idx],
            (None, _) => {}
        }
    }
    text
}

/// Quotes a YAML scalar only when plain syntax could be ambiguous.
fn yaml_scalar(value: &str) -> String {
    let safe_plain = !value.is_empty()
        && !matches!(value.as_bytes()[0], b'-' | b'?' | b':' | b',' | b'[' | b']' | b'{' | b'}' | b'#' | b'&' | b'*' | b'!' | b'|' | b'>' | b'\'' | b'"' | b'%' | b'@' | b'`' | b' ')
        && !value.contains(": ")
        && !value.contains(" #")
        && !value.ends_with(':')
        && !value.ends_with(' ')
        && !matches!(value.to_ascii_lowercase().as_str(), "true" | "false" | "null" | "yes" | "no" | "~");
    if safe_plain {
        value.to_owned()
    } else {
        serde_json::to_string(value).expect("string serializes")
    }
}

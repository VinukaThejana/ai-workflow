use aiwf::config::{CONFIG_FILE, load_user_config, load_workflow_config, user_config_path};
use aiwf::release::{Version, install_command, latest_release, latest_release_cached};
use aiwf::doctor::{Status, run_doctor};
use aiwf::docs::{fetch_docs, open_or_update_pr, pull_docs, push_docs, view_pr};
use aiwf::guard::{GuardPolicy, Verdict, judge};
use aiwf::issues::Level;
use aiwf::sync::{codegraph_indexer, sync_workspace};
use aiwf::validate::validate_docs_repo;
use clap::{Parser, Subcommand};
use serde::Deserialize;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// What every `DOCS_REPO` argument means. One wording, so the commands can't drift apart.
const DOCS_REPO_HELP: &str = "The project's docs repo: the folder with aiwf.yaml, ARCHITECTURE.md, \
prds/ and specs/";

/// Pandyt's requirement → PRD → spec → ticket workflow.
#[derive(Parser)]
#[command(name = "aiwf", version, after_help = "\
DOCS_REPO is the project's docs repo, the folder with aiwf.yaml (e.g. ~/projects/pandyt/workflow/acme/docs).
Run commands from inside it and you can leave it out.

Examples:
  aiwf init                                           start a new project's aiwf.yaml
  aiwf doctor                                         check this machine only
  aiwf doctor ~/projects/pandyt/workflow/acme/docs    also check the acme project
  cd ~/projects/pandyt/workflow/acme/docs
  aiwf sync                                           clone or update acme's workspace
  aiwf validate                                       check acme's PRDs, specs and tickets")]
struct Cli {
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Set up a docs repo: aiwf.yaml, an ARCHITECTURE.md skeleton, the prds/, specs/ and
    /// architecture/ folders, CODEOWNERS and the CI check. Safe to run again: it adds what's
    /// missing, refreshes the CI check to this aiwf's copy, and never touches the project's own
    /// files. With --user, writes your personal config template instead.
    #[command(after_help = "\
Examples:
  mkdir -p ~/projects/pandyt/workflow/acme/docs && cd $_
  aiwf init                                         set up this folder as acme's docs repo
  aiwf init ~/projects/pandyt/workflow/acme/docs    the same, from anywhere
  aiwf init                                         after `aiwf update`: refresh the CI check
  aiwf init --user                                  write ~/.config/aiwf/config.yaml to edit

Joining a project? Clone its docs repo instead; everything is already there.")]
    Init {
        #[arg(default_value = ".", value_name = "DOCS_REPO", help = DOCS_REPO_HELP)]
        docs: PathBuf,
        /// Write your personal config template (~/.config/aiwf/config.yaml, or $AIWF_CONFIG)
        /// instead. Needed only for an SSH alias, Jira, or a workspace in another place.
        #[arg(long, conflicts_with = "docs")]
        user: bool,
    },
    /// Install the newest aiwf release (a vX.Y.Z tag on GitHub), then tell you to run
    /// `aiwf sync` so your workspaces get its skills.
    Update,
    /// Check a docs repo's aiwf.yaml, PRD, spec and ticket headers. Exits 1 on any error.
    #[command(after_help = "\
Examples:
  aiwf validate                                         from inside the docs repo
  aiwf validate ~/projects/pandyt/workflow/acme/docs    from anywhere")]
    Validate {
        #[arg(default_value = ".", value_name = "DOCS_REPO", help = DOCS_REPO_HELP)]
        docs: PathBuf,
    },
    /// Clone or fast-forward the workspace repos, index them and rewrite the safety settings.
    /// Remote URLs pass through `remoteRewrites` in ~/.config/aiwf/config.yaml (or $AIWF_CONFIG).
    /// Exits 1 if any repo was skipped.
    #[command(after_help = "\
Examples:
  aiwf sync                                         from inside the docs repo
  aiwf sync ~/projects/pandyt/workflow/acme/docs    from anywhere

The workspace it fills is the `workspace` in that repo's aiwf.yaml (or your personal override).")]
    Sync {
        #[arg(default_value = ".", value_name = "DOCS_REPO", help = DOCS_REPO_HELP)]
        docs: PathBuf,
    },
    /// Claude Code PreToolUse hook: reads the hook JSON on stdin, exits 2 to block a command, and
    /// approves the workflow's own commands so they run without a prompt.
    Guard {
        /// The workspace's `.aiwf/guard.json`.
        policy: PathBuf,
    },
    /// Commands the agent runs on the docs repo.
    Docs {
        #[command(subcommand)]
        action: DocsCmd,
    },
    /// Safely manage repos declared in `aiwf.yaml` without touching sandbox or deny settings.
    Repo {
        #[command(subcommand)]
        action: RepoCmd,
    },
    /// Check this machine's setup: tools, personal config and, given a docs repo, that
    /// project's config, repo access and workspace. Run inside a docs repo, it checks that
    /// project too. Run it first. Exits 1 on any failure.
    #[command(after_help = "\
Examples:
  aiwf doctor                                         this machine; inside a docs repo, that project too
  aiwf doctor ~/projects/pandyt/workflow/acme/docs    also the acme project: repo access, Jira, workspace")]
    Doctor {
        /// The project's docs repo: the folder with aiwf.yaml. Leave it out to check this
        /// machine, plus the docs repo you're in, if any.
        #[arg(value_name = "DOCS_REPO")]
        docs: Option<PathBuf>,
    },
    /// Check that every `repo/path[:line]` cited in the architecture map, evidence notes and specs
    /// exists in the workspace clones. Exits 1 on any missing file or out-of-range line.
    #[command(after_help = "\
Examples:
  aiwf citations                                                            everything, from inside the docs repo
  aiwf citations prds/driver-earnings/inputs/2026-11-09-AC-12-evidence.md   one document
  aiwf citations --docs ~/projects/pandyt/workflow/acme/docs                from anywhere")]
    Citations {
        #[arg(long, default_value = ".", value_name = "DOCS_REPO", help = DOCS_REPO_HELP)]
        docs: PathBuf,
        /// Documents to check; by default ARCHITECTURE.md, architecture/*.md, evidence notes and specs.
        files: Vec<PathBuf>,
    },
    /// Print the content hashes specs and tickets pin: a PRD's requirements (for a spec's
    /// `prd.brs`), or a spec (for its tickets' `specHash`).
    #[command(after_help = "\
Examples, from inside the docs repo:
  aiwf hash prd driver-earnings             every BR of prds/driver-earnings/prd.md
  aiwf hash prd driver-earnings BR-1 BR-3   only those BRs
  aiwf hash spec AC-12                      specs/AC-12-evening-boost/spec.md, by its key
  aiwf hash spec AC-12-evening-boost        the same spec, by its folder name")]
    Hash {
        #[arg(long, default_value = ".", value_name = "DOCS_REPO", help = DOCS_REPO_HELP)]
        docs: PathBuf,
        #[command(subcommand)]
        what: HashCmd,
    },
    /// Show how far each repo a spec pins has moved in the workspace, and which files the spec
    /// cites have changed. `/tickets` runs it before writing tickets.
    #[command(after_help = "\
SPEC is one spec inside the repo; --docs is the whole docs repo.

Examples:
  aiwf drift AC-12                                                 from inside the docs repo, by the spec's key
  aiwf drift AC-12-evening-boost                                   the same spec, by its folder name under specs/
  aiwf drift --docs ~/projects/pandyt/workflow/acme/docs AC-12     from anywhere")]
    Drift {
        #[arg(long, default_value = ".", value_name = "DOCS_REPO", help = DOCS_REPO_HELP)]
        docs: PathBuf,
        /// One spec: its Jira key (e.g. AC-12) or its folder name under specs/ (e.g.
        /// AC-12-evening-boost).
        spec: String,
    },
    /// Read and write Jira for the skills. Writes act as you: your personal config's
    /// `jira.email` plus an API token in $AIWF_JIRA_TOKEN.
    #[command(after_help = "\
The docs repo's aiwf.yaml gives the Jira site and project key.

Examples, from inside the docs repo:
  aiwf jira show AC-12
  aiwf jira comment AC-12 --file comment.md
  aiwf jira create --summary \"Evening boost\" --file ticket.md --label backend")]
    Jira {
        #[arg(long, default_value = ".", value_name = "DOCS_REPO", help = DOCS_REPO_HELP)]
        docs: PathBuf,
        #[command(subcommand)]
        action: JiraCmd,
    },
}

#[derive(Subcommand)]
enum DocsCmd {
    /// Sync the workspace's read-only code repos AND fetch the docs repo's remote branches.
    /// Runs outside the sandbox (`aiwf sync` adds this exact call to `excludedCommands`).
    Sync {
        /// The workspace's `.aiwf/guard.json`, which names the docs repo.
        policy: PathBuf,
    },
    /// Fetch all branches from the docs repo's origin, safely fast-forward the base branch, and
    /// print the docs repo's git status (branch, dirty files, ahead/behind, merged state).
    Fetch {
        /// The workspace's `.aiwf/guard.json`, which names the docs repo.
        policy: PathBuf,
    },
    /// Fetch and fast-forward the docs repo's current branch from origin.
    Pull {
        /// The workspace's `.aiwf/guard.json`, which names the docs repo.
        policy: PathBuf,
    },
    /// Push the docs repo's current branch to origin. Refuses the base branch and never forces.
    Push {
        /// The workspace's `.aiwf/guard.json`, which names the docs repo.
        policy: PathBuf,
    },
    /// Push the docs repo's current branch and create or update its GitHub PR from
    /// `<workspace>/.aiwf/pr.md`. Refuses the base branch.
    Pr {
        /// The workspace's `.aiwf/guard.json`, which names the docs repo.
        policy: PathBuf,
    },
    /// Inspect the current docs branch's GitHub PR (status, CI checks, reviews and comments), or
    /// list open PRs when on the base branch.
    PrView {
        /// The workspace's `.aiwf/guard.json`, which names the docs repo.
        policy: PathBuf,
    },
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum VisibilityArg {
    Private,
    Internal,
    Public,
}

impl From<VisibilityArg> for aiwf::repo::Visibility {
    fn from(arg: VisibilityArg) -> Self {
        match arg {
            VisibilityArg::Private => Self::Private,
            VisibilityArg::Internal => Self::Internal,
            VisibilityArg::Public => Self::Public,
        }
    }
}

#[derive(Subcommand)]
enum RepoCmd {
    /// Add an existing repo to `aiwf.yaml` (and optionally to existing layers), verify
    /// reachability, validate the config, and sync the workspace so the new clone is usable.
    #[command(after_help = "\
Examples:
  aiwf repo add git@github.com:org/payments.git --language typescript --role backend --layer api
  aiwf repo add org/payments --language go --layer api
  aiwf repo add --docs ~/projects/pandyt/workflow/acme/docs org/payments --branch development")]
    Add {
        #[arg(long, default_value = ".", value_name = "DOCS_REPO", help = DOCS_REPO_HELP)]
        docs: PathBuf,
        /// SSH URL, HTTPS URL, local path, or GitHub `owner/repo` shorthand.
        remote: String,
        /// Workspace folder name (defaults to the repo name from the remote URL).
        #[arg(long)]
        name: Option<String>,
        /// Base branch (auto-detected from the remote's default branch when omitted).
        #[arg(long)]
        branch: Option<String>,
        /// Main language, e.g. typescript, go, dart, rust (shown to the agent).
        #[arg(long)]
        language: Option<String>,
        /// Optional role, e.g. backend, mobile, library (shown to the agent).
        #[arg(long)]
        role: Option<String>,
        /// Existing layer id(s) in `aiwf.yaml` that should also list this repo (repeatable).
        #[arg(long = "layer")]
        layers: Vec<String>,
        /// Update `aiwf.yaml` without running `aiwf sync` afterwards.
        #[arg(long)]
        no_sync: bool,
    },
    /// Create a new GitHub repo with `gh` (private by default, initialized with a README), add it
    /// to `aiwf.yaml` (and optionally to existing layers), validate, and sync the workspace.
    #[command(after_help = "\
Examples:
  aiwf repo create org/payments --language typescript --role backend --layer api
  aiwf repo create --docs ~/projects/pandyt/workflow/acme/docs org/payments --description \"Payments service\" --branch development")]
    Create {
        #[arg(long, default_value = ".", value_name = "DOCS_REPO", help = DOCS_REPO_HELP)]
        docs: PathBuf,
        /// GitHub `<owner>/<repo>` slug, e.g. `Edine-Services/ting-payments`.
        slug: String,
        /// Repository visibility on GitHub.
        #[arg(long, value_enum, default_value_t = VisibilityArg::Private)]
        visibility: VisibilityArg,
        /// Optional single-line GitHub repository description.
        #[arg(long)]
        description: Option<String>,
        /// Workspace folder name (defaults to the repo part of `<owner>/<repo>`).
        #[arg(long)]
        name: Option<String>,
        /// Base branch (defaults to GitHub's created default branch; if different, created on GitHub).
        #[arg(long)]
        branch: Option<String>,
        /// Main language, e.g. typescript, go, dart, rust (shown to the agent).
        #[arg(long)]
        language: Option<String>,
        /// Optional role, e.g. backend, mobile, library (shown to the agent).
        #[arg(long)]
        role: Option<String>,
        /// Existing layer id(s) in `aiwf.yaml` that should also list this repo (repeatable).
        #[arg(long = "layer")]
        layers: Vec<String>,
        /// Create the repo and update `aiwf.yaml` without running `aiwf sync` afterwards.
        #[arg(long)]
        no_sync: bool,
    },
}

#[derive(Subcommand)]
enum HashCmd {
    /// Requirement hashes of `prds/<area>/prd.md`, as a `brs:` map to paste into a spec header.
    /// Name BRs to pin only those; otherwise every requirement is printed.
    Prd { area: String, brs: Vec<String> },
    /// The hash of a spec's body, for its tickets' `specHash`. Takes its key or folder name.
    Spec { spec: String },
}

#[derive(Subcommand)]
enum JiraCmd {
    /// Print an issue as markdown: summary, type, status, labels, description, recent comments.
    Show {
        #[arg(value_parser = jira_key)]
        key: String,
    },
    /// Add a comment from a markdown file.
    Comment {
        #[arg(value_parser = jira_key)]
        key: String,
        #[arg(long)]
        file: PathBuf,
    },
    /// Move an issue to the named status, e.g. CLARIFICATION.
    Transition {
        #[arg(value_parser = jira_key)]
        key: String,
        status: String,
    },
    /// Create an issue in the project's Jira project from a markdown file; prints its key.
    Create {
        #[arg(long)]
        summary: String,
        #[arg(long)]
        file: PathBuf,
        /// Issue type name as Jira knows it.
        #[arg(long = "type", default_value = "Task")]
        issue_type: String,
        #[arg(long = "label")]
        labels: Vec<String>,
    },
}

/// Accepts only a well-formed Jira key, so nothing else ever reaches a Jira URL.
fn jira_key(value: &str) -> Result<String, String> {
    aiwf::schema::JiraKey::try_from(value.to_owned()).map(String::from)
}

fn main() -> ExitCode {
    match Cli::parse().command {
        Cmd::Init { docs, user: false } => init(&docs),
        Cmd::Init { user: true, .. } => init_user(),
        Cmd::Update => update(),
        Cmd::Validate { docs } => validate(&docs),
        Cmd::Sync { docs } => sync(&docs),
        Cmd::Guard { policy } => guard(&policy),
        Cmd::Docs { action } => docs_cmd(action),
        Cmd::Repo { action } => repo_cmd(action),
        Cmd::Doctor { docs } => {
            // Inside a docs repo, check that project too.
            let here = Path::new(CONFIG_FILE).is_file().then(|| PathBuf::from("."));
            doctor(docs.or(here).as_deref())
        }
        Cmd::Citations { docs, files } => citations(&docs, &files),
        Cmd::Hash { docs, what } => match hash(&docs, what) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("error   {error:#}");
                ExitCode::FAILURE
            }
        },
        Cmd::Drift { docs, spec } => match drift(&docs, &spec) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("error   {error:#}");
                ExitCode::FAILURE
            }
        },
        Cmd::Jira { docs, action } => match jira(&docs, action) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("error   {error:#}");
                ExitCode::FAILURE
            }
        },
    }
}

fn citations(docs: &Path, files: &[PathBuf]) -> ExitCode {
    let (config, user) = match (load_workflow_config(docs), load_user_config(&user_config_path())) {
        (Ok(config), Ok(user)) => (config, user),
        (Err(issue), _) | (_, Err(issue)) => {
            eprintln!("error   {issue}");
            return ExitCode::FAILURE;
        }
    };
    let documents = if files.is_empty() { aiwf::citations::default_documents(docs) } else { files.to_vec() };
    let issues = aiwf::citations::check_citations(&config, &user, docs, &documents);
    for issue in &issues {
        let level = if issue.level == Level::Error { "error" } else { "warning" };
        println!("{level:<7} {issue}");
    }
    let errors = issues.iter().filter(|issue| issue.level == Level::Error).count();
    println!("\n{} document(s): {errors} error(s), {} warning(s)", documents.len(), issues.len() - errors);
    if errors > 0 { ExitCode::FAILURE } else { ExitCode::SUCCESS }
}

fn hash(docs: &Path, what: HashCmd) -> anyhow::Result<()> {
    use aiwf::frontmatter::split;
    use aiwf::hashes::{requirement_hashes, spec_hash};
    let body_of = |path: PathBuf| -> anyhow::Result<String> {
        let text = std::fs::read_to_string(&path).map_err(|error| anyhow::anyhow!("can't read {}: {error}", path.display()))?;
        Ok(split(&text).map_err(anyhow::Error::msg)?.1.to_owned())
    };
    match what {
        HashCmd::Prd { area, brs } => {
            let hashes = requirement_hashes(&body_of(docs.join("prds").join(&area).join("prd.md"))?);
            let picked: Vec<(String, String)> = if brs.is_empty() {
                hashes.into_iter().collect()
            } else {
                brs.iter()
                    .map(|br| hashes.get(br).map(|h| (br.clone(), h.clone())).ok_or_else(|| anyhow::anyhow!("prds/{area}/prd.md has no {br}")))
                    .collect::<anyhow::Result<_>>()?
            };
            let entries: Vec<String> = picked.iter().map(|(br, h)| format!("{br}: {h}")).collect();
            println!("prd: {{ area: {area}, brs: {{ {} }} }}", entries.join(", "));
        }
        HashCmd::Spec { spec } => {
            let folder = aiwf::drift::find_spec(docs, &spec)?;
            println!("specHash: {}", spec_hash(&body_of(folder.join("spec.md"))?));
        }
    }
    Ok(())
}

fn drift(docs: &Path, spec: &str) -> anyhow::Result<()> {
    use aiwf::drift::{Drift, find_spec, spec_drift};
    let config = load_workflow_config(docs).map_err(|issue| anyhow::anyhow!("{issue}"))?;
    let user = load_user_config(&user_config_path()).map_err(|issue| anyhow::anyhow!("{issue}"))?;
    let folder = find_spec(docs, spec)?;
    let results = spec_drift(&config, &user, &folder)?;

    let mut cited_changes = 0;
    for result in &results {
        let short = &result.pinned[..result.pinned.len().min(10)];
        let line = match &result.drift {
            Drift::Unchanged => "unchanged".to_owned(),
            Drift::Moved { commits, cited, others } => {
                cited_changes += cited.len();
                let cited = if cited.is_empty() { "no cited files changed".to_owned() } else { format!("CITED FILES CHANGED: {}", cited.join(", ")) };
                format!("moved {commits} commit(s); {cited}; {others} other file(s) changed")
            }
            Drift::OtherBranch { now } => format!("clone is on '{now}', not the pinned branch"),
            Drift::NotAhead => "clone is behind or diverged from the pin; run aiwf sync, then check again".to_owned(),
            Drift::Unknown { reason } => reason.clone(),
        };
        println!("{:<28} {short:<10} {line}", result.repo);
    }
    println!(
        "\n{}",
        if cited_changes == 0 { "No cited file changed since the spec was written.".to_owned() } else { format!("{cited_changes} cited file(s) changed: check the spec still holds before writing tickets.") }
    );
    Ok(())
}

fn jira(docs: &Path, action: JiraCmd) -> anyhow::Result<()> {
    let config = load_workflow_config(docs).map_err(|issue| anyhow::anyhow!("{issue}"))?;
    let user = load_user_config(&user_config_path()).map_err(|issue| anyhow::anyhow!("{issue}"))?;
    let client = aiwf::jira::Jira::connect(&config, &user)?;
    let read = |file: &Path| std::fs::read_to_string(file).map_err(|error| anyhow::anyhow!("can't read {}: {error}", file.display()));
    match action {
        JiraCmd::Show { key } => print!("{}", client.show(&key)?),
        JiraCmd::Comment { key, file } => {
            client.comment(&key, &read(&file)?)?;
            println!("commented on {key}");
        }
        JiraCmd::Transition { key, status } => {
            client.transition(&key, &status)?;
            println!("{key} → {status}");
        }
        JiraCmd::Create { summary, file, issue_type, labels } => {
            println!("{}", client.create(&config, &issue_type, &summary, &read(&file)?, &labels)?);
        }
    }
    Ok(())
}

fn doctor(docs: Option<&Path>) -> ExitCode {
    let checks = run_doctor(docs, &user_config_path());
    for check in &checks {
        let label = match check.status {
            Status::Ok => "ok",
            Status::Warn => "warn",
            Status::Fail => "fail",
        };
        println!("{label:<5} {}", check.message);
    }
    let failed = checks.iter().filter(|check| check.status == Status::Fail).count();
    if failed > 0 {
        println!("\n{failed} problem(s) to fix before `aiwf sync`.");
        ExitCode::FAILURE
    } else {
        println!("\nReady.");
        ExitCode::SUCCESS
    }
}

fn init(docs: &Path) -> ExitCode {
    let outcomes = match aiwf::init::init_docs_repo(docs) {
        Ok(outcomes) => outcomes,
        Err(error) => {
            eprintln!("error   {error:#}");
            return ExitCode::FAILURE;
        }
    };
    for (path, outcome) in &outcomes {
        let why = match outcome {
            aiwf::init::Outcome::Kept if aiwf::init::SCAFFOLD.iter().any(|file| file.path == path && file.owner == aiwf::init::Owner::Managed) => {
                "  (no aiwf marker: it's your own file; delete it to get aiwf's copy)"
            }
            _ => "",
        };
        println!("{:<9} {path}{why}", outcome.label());
    }
    let created_config = outcomes.iter().any(|(path, outcome)| path == CONFIG_FILE && *outcome == aiwf::init::Outcome::Created);
    if created_config {
        println!(
            "\nnext: fill in aiwf.yaml (its comments explain each field), then run `aiwf validate {}` until it reports 0 errors",
            docs.display()
        );
    }
    ExitCode::SUCCESS
}

fn init_user() -> ExitCode {
    match aiwf::init::write_user_config(&user_config_path()) {
        Ok(path) => {
            println!("wrote {}", path.display());
            println!("next: keep only the parts you need (its comments explain each), then run `aiwf doctor`");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("error   {error:#}");
            ExitCode::FAILURE
        }
    }
}

/// Installs the newest release with cargo, from this person's (rewritten) source URL.
fn update() -> ExitCode {
    let user = match load_user_config(&user_config_path()) {
        Ok(user) => user,
        Err(issue) => {
            eprintln!("error   {issue}");
            return ExitCode::FAILURE;
        }
    };
    let source = aiwf::release::source(&user);
    let latest = match latest_release(&source) {
        Ok(Some(latest)) => latest,
        Ok(None) => {
            eprintln!("error   {source} has no vX.Y.Z release tags yet");
            return ExitCode::FAILURE;
        }
        Err(reason) => {
            eprintln!("error   can't reach {source}: {reason}");
            return ExitCode::FAILURE;
        }
    };
    let current = Version::current();
    if latest <= current {
        println!("aiwf {current} is the newest release.");
        return ExitCode::SUCCESS;
    }
    println!("updating aiwf {current} → {latest}:\n  {}\n", install_command(&source, latest));
    let status = std::process::Command::new("cargo")
        .args(["install", "--locked", "--force", "--git", &source, "--tag", &format!("v{latest}"), "aiwf"])
        .env("CARGO_NET_GIT_FETCH_WITH_CLI", "true")
        .status();
    match status {
        Ok(status) if status.success() => {
            println!("\nupdated to aiwf {latest}. next: run `aiwf sync` in each docs repo, so its workspace gets the new skills, and `aiwf init` there if CHANGELOG.md says the CI check changed");
            ExitCode::SUCCESS
        }
        Ok(_) => {
            eprintln!("error   cargo install failed; see its output above");
            ExitCode::FAILURE
        }
        Err(error) => {
            eprintln!("error   can't run cargo ({error}); is Rust installed?");
            ExitCode::FAILURE
        }
    }
}

fn validate(docs: &Path) -> ExitCode {
    let issues = validate_docs_repo(docs);
    for issue in &issues {
        let level = match issue.level {
            Level::Error => "error",
            Level::Warning => "warning",
        };
        println!("{level:<7} {issue}");
    }
    let errors = issues.iter().filter(|issue| issue.level == Level::Error).count();
    println!("\n{errors} error(s), {} warning(s)", issues.len() - errors);
    if errors > 0 { ExitCode::FAILURE } else { ExitCode::SUCCESS }
}

fn repo_cmd(action: RepoCmd) -> ExitCode {
    let user = match load_user_config(&user_config_path()) {
        Ok(user) => user,
        Err(issue) => {
            eprintln!("error   {issue}");
            return ExitCode::FAILURE;
        }
    };
    let (verb, result) = match action {
        RepoCmd::Add { docs, remote, name, branch, language, role, layers, no_sync } => {
            let request = aiwf::repo::AddRepoRequest { remote, name, branch, language, role, layers, no_sync };
            ("added", aiwf::repo::add_repo(&docs, &user, &request, &codegraph_indexer))
        }
        RepoCmd::Create { docs, slug, visibility, description, name, branch, language, role, layers, no_sync } => {
            let request = aiwf::repo::CreateRepoRequest {
                slug,
                visibility: visibility.into(),
                description,
                name,
                branch,
                language,
                role,
                layers,
                no_sync,
            };
            ("created", aiwf::repo::create_repo(&docs, &user, &request, &codegraph_indexer))
        }
    };
    let outcome = match result {
        Ok(outcome) => outcome,
        Err(error) => {
            eprintln!("error   {error:#}");
            return ExitCode::FAILURE;
        }
    };

    let role_suffix = outcome.role.as_deref().map_or(String::new(), |r| format!(", role: {r}"));
    println!(
        "{verb:<8}{} ({}, branch: {}, language: {}{role_suffix})",
        outcome.name, outcome.remote, outcome.base_branch, outcome.language
    );
    if !outcome.layers.is_empty() {
        println!("layers  updated {}", outcome.layers.join(", "));
    }
    let mut skipped = 0;
    if let Some(workspace) = &outcome.workspace {
        println!("\nworkspace {}\n", workspace.display());
        for result in &outcome.sync_results {
            let commit = result.commit().map_or("", |commit| &commit[..commit.len().min(10)]);
            println!("{:<9} {:<28} {commit:<10} {}", result.label(), result.repo, result.note().unwrap_or_default());
        }
        skipped = outcome.sync_results.iter().filter(|result| result.is_skipped()).count();
        println!("\n{} synced, {skipped} skipped", outcome.sync_results.len() - skipped);
    }
    println!("\nnext: commit {CONFIG_FILE} on a docs branch and open a PR (`aiwf docs pr`) so the team gets this repo too.");
    if skipped > 0 { ExitCode::FAILURE } else { ExitCode::SUCCESS }
}

fn docs_cmd(action: DocsCmd) -> ExitCode {
    let run = |policy_path: &Path, f: fn(&GuardPolicy) -> anyhow::Result<String>| -> ExitCode {
        match read_policy(policy_path).map_err(anyhow::Error::msg).and_then(|policy| f(&policy)) {
            Ok(report) => {
                println!("{report}");
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("error   {error:#}");
                ExitCode::FAILURE
            }
        }
    };
    match action {
        DocsCmd::Sync { policy } => docs_sync(&policy),
        DocsCmd::Fetch { policy } => run(&policy, |p| fetch_docs(p).map(|status| status.format())),
        DocsCmd::Pull { policy } => run(&policy, pull_docs),
        DocsCmd::Push { policy } => run(&policy, push_docs),
        DocsCmd::Pr { policy } => run(&policy, open_or_update_pr),
        DocsCmd::PrView { policy } => run(&policy, view_pr),
    }
}

fn docs_sync(policy_path: &Path) -> ExitCode {
    let policy = match read_policy(policy_path) {
        Ok(policy) => policy,
        Err(error) => {
            eprintln!("error   {error}");
            return ExitCode::FAILURE;
        }
    };
    let code = sync(&policy.docs);
    println!("\ndocs repo ({}):", policy.docs.display());
    match fetch_docs(&policy) {
        Ok(status) => println!("{}", status.format()),
        Err(error) => {
            eprintln!("warning {error:#}");
        }
    }
    code
}

fn sync(docs: &Path) -> ExitCode {
    let config = match load_workflow_config(docs) {
        Ok(config) => config,
        Err(issue) => {
            eprintln!("error   {issue}");
            return ExitCode::FAILURE;
        }
    };
    let user = match load_user_config(&user_config_path()) {
        Ok(user) => user,
        Err(issue) => {
            eprintln!("error   {issue}");
            return ExitCode::FAILURE;
        }
    };
    let (workspace, results) = match sync_workspace(&config, &user, docs, &codegraph_indexer) {
        Ok(outcome) => outcome,
        Err(error) => {
            eprintln!("error   {error:#}");
            return ExitCode::FAILURE;
        }
    };

    println!("workspace {}\n", workspace.display());
    if std::env::current_exe().is_ok_and(|exe| exe.components().any(|part| part.as_os_str() == "target")) {
        eprintln!("warning the guard hook now points at a build folder binary; run sync from the installed aiwf (cargo install --path cli)\n");
    }
    for result in &results {
        let commit = result.commit().map_or("", |commit| &commit[..commit.len().min(10)]);
        println!("{:<9} {:<28} {commit:<10} {}", result.label(), result.repo, result.note().unwrap_or_default());
    }
    let skipped = results.iter().filter(|result| result.is_skipped()).count();
    println!("\n{} synced, {skipped} skipped", results.len() - skipped);
    if let Some(latest) = latest_release_cached(&aiwf::release::source(&user))
        && latest > Version::current()
    {
        println!("\naiwf {latest} is out (you have {}): run `aiwf update`, then sync again", Version::current());
    }
    println!("\nnext: cd {} && claude", workspace.display());
    if skipped > 0 { ExitCode::FAILURE } else { ExitCode::SUCCESS }
}

/// The parts of Claude Code's PreToolUse input the guard reads. Other fields are ignored.
#[derive(Deserialize)]
struct HookInput {
    tool_name: Option<String>,
    tool_input: Option<ToolInput>,
    cwd: Option<PathBuf>,
}

#[derive(Deserialize)]
struct ToolInput {
    command: Option<String>,
}

/// Loads a workspace's `.aiwf/guard.json`.
fn read_policy(path: &Path) -> Result<GuardPolicy, String> {
    std::fs::read_to_string(path)
        .map_err(|error| error.to_string())
        .and_then(|text| serde_json::from_str(&text).map_err(|error| error.to_string()))
        .map_err(|error| format!("can't load policy {} ({error}). Run `aiwf sync`.", path.display()))
}

/// Exit 2 blocks the tool call and shows the reason to the agent. An approval is printed as the
/// hook's `allow` decision; Claude Code's deny and ask rules still apply over it. Otherwise it
/// prints nothing and Claude Code decides. Fails closed on bad input or policy.
fn guard(policy_path: &Path) -> ExitCode {
    let block = |reason: String| {
        eprintln!("{reason}");
        ExitCode::from(2)
    };

    let mut stdin = String::new();
    if let Err(error) = std::io::stdin().read_to_string(&mut stdin) {
        return block(format!("workspace guard: can't read hook input ({error})"));
    }
    let input: HookInput = match serde_json::from_str(&stdin) {
        Ok(input) => input,
        Err(error) => return block(format!("workspace guard: unexpected hook input ({error})")),
    };
    let command = input.tool_input.and_then(|tool| tool.command);
    let (Some("Bash"), Some(command)) = (input.tool_name.as_deref(), command) else {
        return ExitCode::SUCCESS;
    };

    let policy = match read_policy(policy_path) {
        Ok(policy) => policy,
        Err(error) => return block(format!("workspace guard: {error}")),
    };

    let cwd = input.cwd.unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
    match judge(&command, &cwd, &policy) {
        Verdict::Block(reason) => block(reason),
        Verdict::Approve => {
            let decision = serde_json::json!({
                "hookSpecificOutput": {
                    "hookEventName": "PreToolUse",
                    "permissionDecision": "allow",
                    "permissionDecisionReason": "aiwf workflow command",
                }
            });
            println!("{decision}");
            ExitCode::SUCCESS
        }
        Verdict::Defer => ExitCode::SUCCESS,
    }
}

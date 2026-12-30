use aiwf::cloud::{self, CloudSession, Layout};
use aiwf::config::{CONFIG_FILE, load_user_config, load_workflow_config, user_config_path};
use aiwf::release::{Version, install_command, latest_release, latest_release_cached};
use aiwf::doctor::{Status, run_doctor};
use aiwf::docs::{fetch_docs, open_or_update_pr, pull_docs, push_docs, view_pr};
use aiwf::guard::{GuardPolicy, evaluate_hook_json};
use aiwf::issues::Level;
use aiwf::paths::expand_home;
use aiwf::settings::POLICY_FILE;
use aiwf::sync::{codegraph_indexer, sync_workspace};
use aiwf::validate::validate_docs_repo;
use clap::{Parser, Subcommand};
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
        /// instead. Needed only for an SSH alias, a Jira login, or a workspace in another place.
        #[arg(long, conflicts_with_all = ["docs", "docs_store"])]
        user: bool,
        /// Where the documents live: `git` (a git repo; default), `local` (plain folder, no git),
        /// or a remote store (`kan` cards, `kan-documents`, `jira`, `confluence`, `linear`,
        /// `github`).
        #[arg(long, value_enum, default_value_t = DocsStoreArg::Git)]
        docs_store: DocsStoreArg,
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
    /// Pre-tool hook for Claude Code, Gemini CLI and Antigravity: reads hook JSON on stdin,
    /// blocks unsafe code-repo/secret/git actions, and approves the workflow's own commands.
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
    /// Run the workspace inside a Claude Code cloud session (claude.ai/code, or one Claude Duet
    /// starts). Refuses to run anywhere else, since it changes ~/.claude/settings.json.
    Cloud {
        #[command(subcommand)]
        action: CloudCmd,
    },
    /// Check this machine's setup: tools, personal config and, given a docs repo, that
    /// project's config, repo access and workspace. Run inside a docs repo, it checks that
    /// project too. Run it first. Exits 1 on any failure.
    #[command(after_help = "\
Examples:
  aiwf doctor                                         this machine; inside a docs repo, that project too
  aiwf doctor ~/projects/pandyt/workflow/acme/docs    also the acme project: repo access, issue tracker, workspace")]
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
        /// One spec: its key (e.g. AC-12) or its folder name under specs/ (e.g.
        /// AC-12-evening-boost).
        spec: String,
    },
    /// Read and write the project's issue tracker for the skills: Jira, Kan, Linear or GitHub
    /// Issues, as the `tracker:` block (or legacy `jira:`) in aiwf.yaml says. Writes act as you.
    /// `aiwf jira` is the older name, and works the same.
    #[command(alias = "jira", after_help = "\
Credentials, by tracker:
  jira     $AIWF_JIRA_TOKEN, plus `jira.email` in your personal config
  kan      $AIWF_KAN_TOKEN
  linear   $AIWF_LINEAR_TOKEN
  github   $AIWF_GITHUB_TOKEN (or `gh auth token`)

Examples, from inside the docs repo:
  aiwf issue show AC-12
  aiwf issue list --status \"In Progress\"
  aiwf issue comment AC-12 --file comment.md
  aiwf issue transition AC-12 CLARIFICATION
  aiwf issue create --summary \"Evening boost\" --file ticket.md --label backend")]
    Issue {
        #[arg(long, default_value = ".", value_name = "DOCS_REPO", help = DOCS_REPO_HELP)]
        docs: PathBuf,
        #[command(subcommand)]
        action: IssueCmd,
    },
}

/// With `docs.store: kan` in `aiwf.yaml`, `sync`, `fetch`, `pull`, `push` and `publish` work on
/// the Kan docs board instead of git, and `pr`/`pr-view` refuse: review happens in Kan.
#[derive(Subcommand)]
enum DocsCmd {
    /// Sync the workspace's read-only code repos AND fetch the docs repo's remote branches (Kan:
    /// pull the docs board). Runs outside the sandbox (`aiwf sync` adds this exact call to
    /// `excludedCommands`).
    Sync {
        /// The workspace's `.aiwf/guard.json`, which names the docs repo.
        policy: PathBuf,
    },
    /// Fetch all branches from the docs repo's origin, safely fast-forward the base branch, and
    /// print the docs repo's git status (branch, dirty files, ahead/behind, merged state). Kan:
    /// show what a pull would change and which files would publish, changing nothing.
    Fetch {
        /// The workspace's `.aiwf/guard.json`, which names the docs repo.
        policy: PathBuf,
    },
    /// Fetch and fast-forward the docs repo's current branch from origin. Kan: write the docs
    /// board's cards into the docs folder and record which are approved; local edits are never
    /// overwritten.
    Pull {
        /// The workspace's `.aiwf/guard.json`, which names the docs repo.
        policy: PathBuf,
    },
    /// Push the docs repo's current branch to origin. Refuses the base branch and never forces.
    /// Kan: the same as `publish`.
    Push {
        /// The workspace's `.aiwf/guard.json`, which names the docs repo.
        policy: PathBuf,
        /// Kan only: overwrite cards edited in Kan since the last pull.
        #[arg(long)]
        force: bool,
    },
    /// Kan only: validate, then create or update the card of every new or edited document as a
    /// draft (withdrawing any approval of changed text) and comment what changed. Refuses to
    /// overwrite a card edited in Kan since the last pull unless --force. Never approves.
    Publish {
        /// The workspace's `.aiwf/guard.json`, which names the docs repo.
        policy: PathBuf,
        /// Overwrite cards edited in Kan since the last pull.
        #[arg(long)]
        force: bool,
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

#[derive(Subcommand)]
enum CloudCmd {
    /// Add the guard and the session-start hook to the VM's Claude Code settings. The cloud
    /// environment's setup script runs it.
    Install,
    /// Session-start hook: find the docs repo among the attached repos, sync the workspace around
    /// it, and tell Claude about it.
    Start,
    /// Pre-tool hook: `aiwf guard` with this session's policy. Refuses everything before the
    /// first sync.
    Guard,
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum DocsStoreArg {
    Git,
    Local,
    Kan,
    KanDocuments,
    Jira,
    Confluence,
    Linear,
    Github,
}

impl From<DocsStoreArg> for aiwf::schema::DocsStoreKind {
    fn from(arg: DocsStoreArg) -> Self {
        match arg {
            DocsStoreArg::Git => Self::Git,
            DocsStoreArg::Local => Self::Local,
            DocsStoreArg::Kan => Self::Kan,
            DocsStoreArg::KanDocuments => Self::KanDocuments,
            DocsStoreArg::Jira => Self::Jira,
            DocsStoreArg::Confluence => Self::Confluence,
            DocsStoreArg::Linear => Self::Linear,
            DocsStoreArg::Github => Self::GitHub,
        }
    }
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

/// Every KEY is checked against the project's tracker key style before any request, so nothing
/// else ever reaches a tracker URL.
#[derive(Subcommand)]
enum IssueCmd {
    /// Print an issue as markdown: title, type, status, labels, description, recent comments.
    Show { key: String },
    /// List the project's issues (key, title, status, labels), to find a key.
    List {
        /// Only issues in this status (Kan: list; Linear: state; GitHub: open, closed, all or a label).
        #[arg(long, visible_alias = "list")]
        status: Option<String>,
    },
    /// Add a comment from a markdown file.
    Comment {
        key: String,
        #[arg(long)]
        file: PathBuf,
    },
    /// Move an issue to the named status (Kan: list; Linear: state; GitHub: open, closed or a label).
    Transition { key: String, status: String },
    /// Create an issue from a markdown file; prints its key.
    Create {
        #[arg(long)]
        summary: String,
        #[arg(long)]
        file: PathBuf,
        /// Issue type name, for Jira (defaults to `jira.issueTypes.task`). Other trackers refuse it.
        #[arg(long = "type")]
        issue_type: Option<String>,
        #[arg(long = "label")]
        labels: Vec<String>,
        /// Where the issue starts (Kan: list, default `kan.defaultList`; Linear: state).
        #[arg(long, visible_alias = "list")]
        status: Option<String>,
    },
}

fn main() -> ExitCode {
    match Cli::parse().command {
        Cmd::Init { docs, user: false, docs_store } => init(&docs, docs_store.into()),
        Cmd::Init { user: true, .. } => init_user(),
        Cmd::Update => update(),
        Cmd::Validate { docs } => validate(&docs),
        Cmd::Sync { docs } => sync(&docs),
        Cmd::Guard { policy } => guard(&policy),
        Cmd::Docs { action } => docs_cmd(action),
        Cmd::Cloud { action } => cloud_cmd(action),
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
        Cmd::Issue { docs, action } => match issue(&docs, action) {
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

/// Runs one `aiwf issue` command against the project's tracker.
fn issue(docs: &Path, action: IssueCmd) -> anyhow::Result<()> {
    use aiwf::tracker::{NewIssue, check_issue_key, render_issue, render_list};
    let config = load_workflow_config(docs).map_err(|issue| anyhow::anyhow!("{issue}"))?;
    let user = load_user_config(&user_config_path()).map_err(|issue| anyhow::anyhow!("{issue}"))?;
    let client = aiwf::tracker::connect(&config, &user)?;
    let backend = aiwf::tracker::active(&config).expect("connect succeeded, so a tracker is on");
    let read = |file: &Path| std::fs::read_to_string(file).map_err(|error| anyhow::anyhow!("can't read {}: {error}", file.display()));
    match action {
        IssueCmd::Show { key } => {
            check_issue_key(backend, &key)?;
            print!("{}", render_issue(&client.show(&key)?, backend.status_word()));
        }
        IssueCmd::List { status } => print!("{}", render_list(&client.list(status.as_deref())?, backend.status_word())),
        IssueCmd::Comment { key, file } => {
            check_issue_key(backend, &key)?;
            client.comment(&key, &read(&file)?)?;
            println!("commented on {key}");
        }
        IssueCmd::Transition { key, status } => {
            check_issue_key(backend, &key)?;
            client.transition(&key, &status)?;
            println!("{key} → {status}");
        }
        IssueCmd::Create { summary, file, issue_type, labels, status } => {
            let body = read(&file)?;
            let issue = NewIssue { summary: &summary, body: &body, issue_type: issue_type.as_deref(), labels: &labels, status: status.as_deref() };
            println!("{}", client.create(&issue)?);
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

fn init(docs: &Path, store: aiwf::schema::DocsStoreKind) -> ExitCode {
    let outcomes = match aiwf::init::init_docs_folder(docs, store) {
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
    let action_docs = match &action {
        RepoCmd::Add { docs, .. } | RepoCmd::Create { docs, .. } => docs.clone(),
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
    let store = load_workflow_config(&action_docs).map(|config| config.docs.store()).unwrap_or_default();
    if store == aiwf::schema::DocsStoreKind::Local {
        println!("\nnext: {CONFIG_FILE} was updated locally.");
    } else if store.is_remote() {
        println!("\nnext: share the updated {CONFIG_FILE} with the team (it isn't stored in {}), so they get this repo too.", store.label());
    } else {
        println!("\nnext: commit {CONFIG_FILE} on a docs branch and open a PR (`aiwf docs pr`) so the team gets this repo too.");
    }
    if skipped > 0 { ExitCode::FAILURE } else { ExitCode::SUCCESS }
}

fn docs_cmd(action: DocsCmd) -> ExitCode {
    let policy_path = match &action {
        DocsCmd::Sync { policy } | DocsCmd::Fetch { policy } | DocsCmd::Pull { policy } | DocsCmd::Pr { policy } | DocsCmd::PrView { policy } => policy,
        DocsCmd::Push { policy, .. } | DocsCmd::Publish { policy, .. } => policy,
    };
    // `aiwf.yaml` (write-locked to the agent) decides the store; a git docs repo runs exactly as
    // before, even when its config doesn't load.
    if let Ok(policy) = read_policy(policy_path)
        && let Ok(config) = load_workflow_config(&policy.docs)
    {
        match config.docs.store() {
            aiwf::schema::DocsStoreKind::Git => {}
            aiwf::schema::DocsStoreKind::Local => return local_docs_cmd(action, &policy),
            _ => return remote_docs_cmd(action, &policy, &config),
        }
    }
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
        DocsCmd::Push { force: true, .. } => {
            eprintln!("error   the git docs repo is never force-pushed; --force is only for remote docs stores (kan, kan-documents, jira, confluence, linear, github)");
            ExitCode::FAILURE
        }
        DocsCmd::Push { policy, force: false } => run(&policy, push_docs),
        DocsCmd::Publish { .. } => {
            eprintln!("error   `aiwf docs publish` is for remote docs stores (kan, kan-documents, jira, confluence, linear, github); this docs repo is git: use `aiwf docs pr` (or `aiwf docs push`)");
            ExitCode::FAILURE
        }
        DocsCmd::Pr { policy } => run(&policy, open_or_update_pr),
        DocsCmd::PrView { policy } => run(&policy, view_pr),
    }
}

/// `aiwf docs …` for `docs.store: local`: plain folder with no remote sync or PRs.
fn local_docs_cmd(action: DocsCmd, policy: &GuardPolicy) -> ExitCode {
    match action {
        DocsCmd::Sync { .. } => sync(&policy.docs),
        _ => {
            eprintln!("error   this project uses `docs.store: local`: documents live only in {} (no remote pull, publish or PRs)", policy.docs.display());
            ExitCode::FAILURE
        }
    }
}

/// `aiwf docs …` for any remote docs store (`kan`, `kan-documents`, `jira`, `confluence`,
/// `linear`, `github`),
/// through [`aiwf::docs_store`].
fn remote_docs_cmd(action: DocsCmd, policy: &GuardPolicy, config: &aiwf::schema::WorkflowConfig) -> ExitCode {
    use aiwf::docs_store::{connect, publish, pull, status};
    if let DocsCmd::Sync { .. } = action {
        return sync(&policy.docs);
    }
    let store = config.docs.store();
    if let DocsCmd::Pr { .. } | DocsCmd::PrView { .. } = action {
        eprintln!(
            "error   this project's docs are in {}: there are no PRs. Publish with `aiwf docs publish`; review and approval happen on the {}s in {}",
            store.label(),
            store.record_word(),
            store.label(),
        );
        return ExitCode::FAILURE;
    }
    let user = match load_user_config(&user_config_path()) {
        Ok(user) => user,
        Err(issue) => {
            eprintln!("error   {issue}");
            return ExitCode::FAILURE;
        }
    };
    let result = connect(config, &user).and_then(|client| match action {
        DocsCmd::Fetch { .. } => status(client.as_ref(), &policy.docs).map(|report| report.format("status")).map(|text| (text, 0)),
        DocsCmd::Pull { .. } => pull(client.as_ref(), &policy.docs, false).map(|report| (report.format("pulled"), report.problems())),
        DocsCmd::Push { force, .. } | DocsCmd::Publish { force, .. } => {
            publish(client.as_ref(), &policy.docs, config, force).map(|report| (report.format("published"), report.problems()))
        }
        DocsCmd::Sync { .. } | DocsCmd::Pr { .. } | DocsCmd::PrView { .. } => unreachable!("handled above"),
    });
    match result {
        Ok((report, problems)) => {
            println!("{report}");
            if problems > 0 { ExitCode::FAILURE } else { ExitCode::SUCCESS }
        }
        Err(error) => {
            eprintln!("error   {error:#}");
            ExitCode::FAILURE
        }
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

    if user.cloud
        && let Err(error) = cloud::workspace_permissions(&workspace)
            .and_then(|permissions| cloud::add_settings(&expand_home(cloud::USER_SETTINGS_FILE), &permissions))
    {
        eprintln!("error   can't add the workspace's permission rules to {}: {error:#}", cloud::USER_SETTINGS_FILE);
        return ExitCode::FAILURE;
    }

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
    let mut docs_problems = 0;
    if config.docs.is_remote() {
        let store = config.docs.store();
        println!("\ndocs ({}):", store.label());
        match aiwf::docs_store::connect(&config, &user).and_then(|client| aiwf::docs_store::pull(client.as_ref(), docs, false)) {
            Ok(report) => {
                println!("{}", report.format("pulled"));
                docs_problems = report.problems();
            }
            Err(error) => {
                eprintln!("error   can't pull docs from {}: {error:#}", store.label());
                docs_problems = 1;
            }
        }
    }
    println!("\nnext: cd {} && <start your agent: claude | gemini | agy | codex>", workspace.display());
    if skipped > 0 || docs_problems > 0 { ExitCode::FAILURE } else { ExitCode::SUCCESS }
}

fn cloud_cmd(action: CloudCmd) -> ExitCode {
    if !cloud::in_cloud() {
        eprintln!(
            "error   `aiwf cloud` runs only in a Claude Code cloud session (CLAUDE_CODE_REMOTE=true), because it changes {}",
            cloud::USER_SETTINGS_FILE
        );
        // 2 makes Claude Code refuse the tool call, so a guard that can't run never lets one through.
        return ExitCode::from(2);
    }
    match action {
        CloudCmd::Install => cloud_install(),
        CloudCmd::Start => {
            let outcome = cloud_start();
            let outcome = outcome.as_ref().map(|(workspace, report)| (workspace.as_path(), report.as_str()));
            println!("{}", cloud::start_response(outcome.map_err(|error| format!("{error:#}"))));
            ExitCode::SUCCESS
        }
        CloudCmd::Guard => match CloudSession::load(&user_config_path()) {
            Some(session) => guard(&session.workspace.join(POLICY_FILE)),
            None => {
                eprintln!("workspace guard: this cloud session has no aiwf workspace yet, so no command may run");
                ExitCode::from(2)
            }
        },
    }
}

fn cloud_install() -> ExitCode {
    let installed = std::env::current_exe()
        .map_err(anyhow::Error::from)
        .and_then(|binary| cloud::add_settings(&expand_home(cloud::USER_SETTINGS_FILE), &cloud::bootstrap_settings(&binary)));
    match installed {
        Ok(()) => {
            println!("added the aiwf guard and session-start hook to {}", cloud::USER_SETTINGS_FILE);
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("error   {error:#}");
            ExitCode::FAILURE
        }
    }
}

/// Sets up the session's workspace and returns it with the sync report. The sync runs as its own
/// `aiwf sync`, so it's the same one the engineer would run and its output stays off this hook's
/// stdout.
fn cloud_start() -> anyhow::Result<(PathBuf, String)> {
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input)?;
    let started_in = serde_json::from_str::<serde_json::Value>(&input).ok().and_then(|value| value["cwd"].as_str().map(PathBuf::from));
    let start = started_in.map_or_else(std::env::current_dir, Ok)?;
    let fallback = std::env::var_os(cloud::DOCS_VAR).map(PathBuf::from);
    let Layout { docs, workspace } = cloud::locate(&start, fallback.as_deref())?;

    let config = load_workflow_config(&docs).map_err(|issue| anyhow::anyhow!("{issue}"))?;
    if config.docs.store() == aiwf::schema::DocsStoreKind::Local {
        anyhow::bail!("this project uses `docs.store: local`, and a cloud session's files are deleted with its VM. Use a git or remote docs store");
    }
    CloudSession { project: config.project.to_string(), workspace: workspace.clone() }.save(&user_config_path())?;

    let output = std::process::Command::new(std::env::current_exe()?).arg("sync").arg(&docs).output()?;
    let report = format!("{}{}", String::from_utf8_lossy(&output.stderr), String::from_utf8_lossy(&output.stdout));
    // Skipped repos also fail a sync, and the report says why. Without a policy there's no workspace.
    if !workspace.join(POLICY_FILE).is_file() {
        anyhow::bail!("{}", report.trim());
    }
    Ok((workspace, report))
}

/// Loads a workspace's `.aiwf/guard.json`.
fn read_policy(path: &Path) -> Result<GuardPolicy, String> {
    std::fs::read_to_string(path)
        .map_err(|error| error.to_string())
        .and_then(|text| serde_json::from_str(&text).map_err(|error| error.to_string()))
        .map_err(|error| format!("can't load policy {} ({error}). Run `aiwf sync`.", path.display()))
}

/// Evaluates a pre-tool hook call from Claude Code, Gemini CLI or Antigravity. Fails closed on
/// unreadable stdin or policy.
fn guard(policy_path: &Path) -> ExitCode {
    let block = |reason: String| {
        eprintln!("{reason}");
        ExitCode::from(2)
    };

    let mut stdin = String::new();
    if let Err(error) = std::io::stdin().read_to_string(&mut stdin) {
        return block(format!("workspace guard: can't read hook input ({error})"));
    }

    let policy = match read_policy(policy_path) {
        Ok(policy) => policy,
        Err(error) => return block(format!("workspace guard: {error}")),
    };

    let fallback_cwd = std::env::current_dir().unwrap_or_default();
    let response = evaluate_hook_json(&stdin, &policy, &fallback_cwd);
    if let Some(out) = response.stdout {
        println!("{out}");
    }
    if let Some(err) = response.stderr {
        eprintln!("{err}");
    }
    ExitCode::from(response.exit_code)
}

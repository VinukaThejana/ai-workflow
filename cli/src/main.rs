use aiwf::config::{load_user_config, load_workflow_config, user_config_path};
use aiwf::doctor::{Status, run_doctor};
use aiwf::guard::{GuardPolicy, check_command};
use aiwf::issues::Level;
use aiwf::sync::{codegraph_indexer, sync_workspace};
use aiwf::validate::validate_specs_repo;
use clap::{Parser, Subcommand};
use serde::Deserialize;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// Pandyt's requirement → PRD → spec → ticket workflow.
#[derive(Parser)]
#[command(name = "aiwf", version)]
struct Cli {
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Check a specs repo's workflow.yaml, PRD, spec and ticket headers. Exits 1 on any error.
    Validate {
        #[arg(default_value = ".")]
        specs: PathBuf,
    },
    /// Clone or fast-forward the workspace repos, index them and rewrite the safety settings.
    /// Remote URLs pass through `remoteRewrites` in ~/.config/aiwf/config.yaml (or $AIWF_CONFIG).
    /// Exits 1 if any repo was skipped.
    Sync {
        #[arg(default_value = ".")]
        specs: PathBuf,
    },
    /// Claude Code PreToolUse hook: reads the hook JSON on stdin and exits 2 to block a command.
    Guard {
        /// The workspace's `.aiwf/guard.json`.
        policy: PathBuf,
    },
    /// Check this machine's setup: tools, personal config and, given a specs folder, that
    /// project's config, repo access and workspace. Run it first. Exits 1 on any failure.
    Doctor {
        specs: Option<PathBuf>,
    },
    /// Check that every `repo/path[:line]` cited in the platform map, evidence notes and specs
    /// exists in the workspace clones. Exits 1 on any missing file or out-of-range line.
    Citations {
        /// The project's specs folder.
        #[arg(long, default_value = ".")]
        specs: PathBuf,
        /// Documents to check; by default PLATFORM.md, platform/*.md, evidence notes and specs.
        files: Vec<PathBuf>,
    },
    /// Print the content hashes specs and tickets pin: a PRD's requirements (for a spec's
    /// `prd.brs`), or a spec (for its tickets' `specHash`).
    Hash {
        /// The project's specs folder.
        #[arg(long, default_value = ".")]
        specs: PathBuf,
        #[command(subcommand)]
        what: HashCmd,
    },
    /// Show how far each repo a spec pins has moved in the workspace, and which files the spec
    /// cites have changed. `/tickets` runs it before writing tickets.
    Drift {
        /// The project's specs folder.
        #[arg(long, default_value = ".")]
        specs: PathBuf,
        /// The spec's Jira key (e.g. PROJ-12) or its folder name under specs/.
        spec: String,
    },
    /// Read and write Jira for the skills. Writes act as you: your personal config's
    /// `jira.email` plus an API token in $AIWF_JIRA_TOKEN.
    Jira {
        /// The project's specs folder (for the Jira site and project key).
        #[arg(long, default_value = ".")]
        specs: PathBuf,
        #[command(subcommand)]
        action: JiraCmd,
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
        Cmd::Validate { specs } => validate(&specs),
        Cmd::Sync { specs } => sync(&specs),
        Cmd::Guard { policy } => guard(&policy),
        Cmd::Doctor { specs } => doctor(specs.as_deref()),
        Cmd::Citations { specs, files } => citations(&specs, &files),
        Cmd::Hash { specs, what } => match hash(&specs, what) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("error   {error:#}");
                ExitCode::FAILURE
            }
        },
        Cmd::Drift { specs, spec } => match drift(&specs, &spec) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("error   {error:#}");
                ExitCode::FAILURE
            }
        },
        Cmd::Jira { specs, action } => match jira(&specs, action) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("error   {error:#}");
                ExitCode::FAILURE
            }
        },
    }
}

fn citations(specs: &Path, files: &[PathBuf]) -> ExitCode {
    let (config, user) = match (load_workflow_config(specs), load_user_config(&user_config_path())) {
        (Ok(config), Ok(user)) => (config, user),
        (Err(issue), _) | (_, Err(issue)) => {
            eprintln!("error   {issue}");
            return ExitCode::FAILURE;
        }
    };
    let documents = if files.is_empty() { aiwf::citations::default_documents(specs) } else { files.to_vec() };
    let issues = aiwf::citations::check_citations(&config, &user, specs, &documents);
    for issue in &issues {
        let level = if issue.level == Level::Error { "error" } else { "warning" };
        println!("{level:<7} {issue}");
    }
    let errors = issues.iter().filter(|issue| issue.level == Level::Error).count();
    println!("\n{} document(s): {errors} error(s), {} warning(s)", documents.len(), issues.len() - errors);
    if errors > 0 { ExitCode::FAILURE } else { ExitCode::SUCCESS }
}

fn hash(specs: &Path, what: HashCmd) -> anyhow::Result<()> {
    use aiwf::frontmatter::split;
    use aiwf::hashes::{requirement_hashes, spec_hash};
    let body_of = |path: PathBuf| -> anyhow::Result<String> {
        let text = std::fs::read_to_string(&path).map_err(|error| anyhow::anyhow!("can't read {}: {error}", path.display()))?;
        Ok(split(&text).map_err(anyhow::Error::msg)?.1.to_owned())
    };
    match what {
        HashCmd::Prd { area, brs } => {
            let hashes = requirement_hashes(&body_of(specs.join("prds").join(&area).join("prd.md"))?);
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
            let folder = aiwf::drift::find_spec(specs, &spec)?;
            println!("specHash: {}", spec_hash(&body_of(folder.join("spec.md"))?));
        }
    }
    Ok(())
}

fn drift(specs: &Path, spec: &str) -> anyhow::Result<()> {
    use aiwf::drift::{Drift, find_spec, spec_drift};
    let config = load_workflow_config(specs).map_err(|issue| anyhow::anyhow!("{issue}"))?;
    let user = load_user_config(&user_config_path()).map_err(|issue| anyhow::anyhow!("{issue}"))?;
    let folder = find_spec(specs, spec)?;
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

fn jira(specs: &Path, action: JiraCmd) -> anyhow::Result<()> {
    let config = load_workflow_config(specs).map_err(|issue| anyhow::anyhow!("{issue}"))?;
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

fn doctor(specs: Option<&Path>) -> ExitCode {
    let checks = run_doctor(specs, &user_config_path());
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

fn validate(specs: &Path) -> ExitCode {
    let issues = validate_specs_repo(specs);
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

fn sync(specs: &Path) -> ExitCode {
    let config = match load_workflow_config(specs) {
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
    let (workspace, results) = match sync_workspace(&config, &user, specs, &codegraph_indexer) {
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

/// Exit 2 blocks the tool call and shows the reason to the agent. Fails closed on bad input or policy.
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

    let policy: GuardPolicy = match std::fs::read_to_string(policy_path)
        .map_err(|error| error.to_string())
        .and_then(|text| serde_json::from_str(&text).map_err(|error| error.to_string()))
    {
        Ok(policy) => policy,
        Err(error) => return block(format!("workspace guard: can't load policy ({error}). Run `aiwf sync`.")),
    };

    let cwd = input.cwd.unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
    match check_command(&command, &cwd, &policy) {
        Some(reason) => block(reason),
        None => ExitCode::SUCCESS,
    }
}

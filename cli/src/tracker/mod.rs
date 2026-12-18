//! The issue tracker layer: everything `aiwf` does with Jira, Kan, Linear or GitHub Issues goes
//! through the two traits here, so validation, the sandbox, the guard, doctor and the skills never
//! name a backend.
//!
//! - [`TrackerBackend`] is implemented by each backend's `aiwf.yaml` struct and needs no
//!   credentials: its name, key style, sandbox hosts and the words the skills use. `aiwf validate`
//!   and `aiwf sync` only ever need this half.
//! - [`IssueTracker`] is a connected client: the reads and writes `aiwf issue` runs.
//!
//! Adding a tracker means a config struct plus a [`crate::schema::Tracker`] variant, an
//! `impl TrackerBackend` for the struct, an `impl IssueTracker` for its client, and one arm in
//! [`configured`].

pub mod github;
pub(crate) mod http;
pub mod jira;
pub mod kan;
pub mod linear;

use crate::schema::{Tracker, UserConfig, WorkflowConfig};
use anyhow::{Result, bail};
use regex::Regex;
use std::sync::LazyLock;

/// A tracker as `aiwf.yaml` declares it. Pure configuration: nothing here touches the network.
pub trait TrackerBackend {
    /// The tracker's name, e.g. "Kan".
    fn name(&self) -> &'static str;
    /// Whether the project has this tracker switched on (`enabled`).
    fn enabled(&self) -> bool;
    /// What the tracker's keys look like.
    fn keys(&self) -> KeyStyle;
    /// Hosts the workspace sandbox lets the agent's shell reach, so `aiwf issue` works inside it.
    fn allowed_domains(&self) -> Vec<String>;
    /// The status, list, state or label for "waiting on answers to open questions".
    fn clarification(&self) -> &str;
    /// What the tracker calls the thing `transition` moves an issue to: "status", "list"…
    fn status_word(&self) -> &'static str;
    /// One sentence on the credentials `aiwf issue` needs, for the skills and error messages.
    fn setup(&self) -> &'static str;
    /// Backend-specific usage notes for the skills' tracker reference. May be empty.
    fn notes(&self) -> &'static str;
    /// A client acting as this person.
    fn connect(&self, user: &UserConfig) -> Result<Box<dyn IssueTracker>>;
}

/// A connected tracker client. Every write is seen by the client, so the guard never
/// auto-approves the commands that call `comment`, `transition` or `create`.
pub trait IssueTracker {
    /// Confirms the credentials and the configured project, board, team or repo; describes them.
    fn doctor(&self) -> Result<String>;
    /// One issue with its recent comments.
    fn show(&self, key: &str) -> Result<IssueView>;
    /// The project's issues, optionally only those in the named status (case-insensitive).
    fn list(&self, status: Option<&str>) -> Result<Vec<IssueSummary>>;
    /// Adds a comment written in markdown.
    fn comment(&self, key: &str, markdown: &str) -> Result<()>;
    /// Moves the issue to the named status, list, state or label (case-insensitive).
    fn transition(&self, key: &str, status: &str) -> Result<()>;
    /// Creates an issue and returns its key.
    fn create(&self, issue: &NewIssue<'_>) -> Result<String>;
}

/// An issue as `aiwf issue show` prints it, whatever the backend.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct IssueView {
    pub key: String,
    /// The tracker's own id, when it differs from the key people use (a Kan card's public id).
    pub id: Option<String>,
    pub title: String,
    /// The issue type, for trackers that have them (Jira).
    pub kind: Option<String>,
    pub status: String,
    pub labels: Vec<String>,
    pub description: String,
    pub url: Option<String>,
    /// Oldest first.
    pub comments: Vec<IssueComment>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssueComment {
    pub author: String,
    /// `YYYY-MM-DD`, or empty when the tracker doesn't say.
    pub date: String,
    pub body: String,
}

/// One line of `aiwf issue list`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssueSummary {
    pub key: String,
    pub title: String,
    pub status: String,
    pub labels: Vec<String>,
}

/// What `aiwf issue create` asks for.
#[derive(Debug, Clone, Copy)]
pub struct NewIssue<'a> {
    pub summary: &'a str,
    /// The description, in markdown.
    pub body: &'a str,
    /// The issue type name, for trackers that have them (Jira). Others refuse one.
    pub issue_type: Option<&'a str>,
    pub labels: &'a [String],
    /// Where the issue starts; each backend has its own default.
    pub status: Option<&'a str>,
}

static PREFIXED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Z][A-Z0-9]*-\d+$").expect("valid pattern"));
static KAN_CARD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[a-z0-9]{12}$").expect("valid pattern"));
static KAN_NUMBERED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^[A-Z][A-Z0-9]*-\d+$").expect("valid pattern"));
static GITHUB: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^GH-[1-9]\d*$").expect("valid pattern"));
static DRAFT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^DRAFT-\d+$").expect("valid pattern"));

/// The shape of a tracker's issue keys. Documents may also use a `DRAFT-n` key until the issue
/// exists; issue keys on tickets and in `aiwf issue` commands must be real.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyStyle {
    /// `PROJ-123`: Jira, Linear, and projects without a tracker.
    Prefixed,
    /// A Kan card: its workspace prefix and number, e.g. `BET-12` (any case in commands), or
    /// its public id, e.g. `u53izm228xhr`.
    KanCard,
    /// `GH-123`: the issue's number in the configured repo.
    GitHub,
}

impl KeyStyle {
    /// Whether `key` is a real key of this style.
    pub fn is_issue_key(self, key: &str) -> bool {
        match self {
            Self::Prefixed => PREFIXED.is_match(key),
            Self::KanCard => KAN_CARD.is_match(key) || (KAN_NUMBERED.is_match(key) && !DRAFT.is_match(&key.to_ascii_uppercase())),
            Self::GitHub => GITHUB.is_match(key),
        }
    }

    /// Whether `key` may name a document: a real key, or `DRAFT-n`.
    pub fn is_document_key(self, key: &str) -> bool {
        self.is_issue_key(key) || DRAFT.is_match(key)
    }

    /// An example key, for the skills.
    pub fn example(self) -> &'static str {
        match self {
            Self::Prefixed => "PROJ-123",
            Self::KanCard => "BET-12",
            Self::GitHub => "GH-123",
        }
    }

    /// The key's shape in words, for error messages.
    pub fn describe(self) -> &'static str {
        match self {
            Self::Prefixed => "a key like 'PROJ-123'",
            Self::KanCard => "a Kan card key like 'BET-12' or card id like 'u53izm228xhr'",
            Self::GitHub => "a GitHub issue key like 'GH-123'",
        }
    }
}

/// The tracker `aiwf.yaml` declares, on or off: `tracker:` if present, else the legacy `jira:`.
pub fn configured(config: &WorkflowConfig) -> Option<&dyn TrackerBackend> {
    match &config.tracker {
        Some(Tracker::Off) => None,
        Some(Tracker::Jira(jira)) => Some(jira),
        Some(Tracker::Kan(kan)) => Some(kan),
        Some(Tracker::Linear(linear)) => Some(linear),
        Some(Tracker::GitHub(github)) => Some(github),
        None => config.jira.as_ref().map(|jira| jira as &dyn TrackerBackend),
    }
}

/// The tracker the project uses, if it's switched on.
pub fn active(config: &WorkflowConfig) -> Option<&dyn TrackerBackend> {
    configured(config).filter(|backend| backend.enabled())
}

/// Why the config's tracker settings contradict each other, if they do: `tracker:` and the
/// legacy `jira:` can't both be on. Checked when `aiwf.yaml` is loaded.
pub fn conflict(config: &WorkflowConfig) -> Option<String> {
    let tracker_on = config.tracker.as_ref().is_some_and(|tracker| match tracker {
        Tracker::Off => false,
        Tracker::Jira(jira) => jira.enabled,
        Tracker::Kan(kan) => kan.enabled,
        Tracker::Linear(linear) => linear.enabled,
        Tracker::GitHub(github) => github.enabled,
    });
    let jira_on = config.jira.as_ref().is_some_and(|jira| jira.enabled);
    (tracker_on && jira_on).then(|| {
        "both `tracker:` and the legacy `jira:` are enabled; keep one. To move to `tracker:`, add \
         `kind: jira` to the jira block, rename it to `tracker:`, and delete the old one"
            .to_owned()
    })
}

/// The key style documents in this project must use. A switched-off tracker still decides it,
/// since the documents were written against it; with none, keys look like `PROJ-123`.
pub fn key_style(config: &WorkflowConfig) -> KeyStyle {
    configured(config).map_or(KeyStyle::Prefixed, |backend| backend.keys())
}

/// The clarification name the skills use, even with the tracker off (the to-do names it).
pub fn clarification(config: &WorkflowConfig) -> &str {
    configured(config).map_or("CLARIFICATION", |backend| backend.clarification())
}

/// A client for the project's tracker, acting as this person.
pub fn connect(config: &WorkflowConfig, user: &UserConfig) -> Result<Box<dyn IssueTracker>> {
    match active(config) {
        Some(backend) => backend.connect(user),
        None => bail!(
            "no issue tracker is on for project '{}' (aiwf.yaml has no enabled `tracker:` or `jira:`); \
             the skills work from pasted text instead",
            config.project
        ),
    }
}

/// Refuses a key that isn't a real key of the project's tracker, so nothing else reaches a URL.
pub fn check_issue_key(backend: &dyn TrackerBackend, key: &str) -> Result<()> {
    if backend.keys().is_issue_key(key) {
        Ok(())
    } else {
        bail!("'{key}' isn't a {} key: expected {}", backend.name(), backend.keys().describe())
    }
}

/// `aiwf issue show` output: title, type, status, labels, link, description, the last 10 comments.
pub fn render_issue(issue: &IssueView, status_word: &str) -> String {
    let mut facts = Vec::new();
    if let Some(id) = &issue.id {
        facts.push(format!("Id: {id}"));
    }
    if let Some(kind) = &issue.kind {
        facts.push(format!("Type: {kind}"));
    }
    facts.push(format!("{}: {}", capitalized(status_word), dash_if_empty(&issue.status)));
    facts.push(format!("Labels: {}", dash_if_empty(&issue.labels.join(", "))));
    let mut out = format!("# {}: {}\n\n{}\n", issue.key, issue.title, facts.join(" · "));
    if let Some(url) = &issue.url {
        out.push_str(&format!("\n{url}\n"));
    }
    out.push_str(&format!("\n## Description\n\n{}\n", dash_if_empty(issue.description.trim())));
    if !issue.comments.is_empty() {
        out.push_str("\n## Comments\n");
        let skip = issue.comments.len().saturating_sub(10);
        for comment in &issue.comments[skip..] {
            let date = if comment.date.is_empty() { String::new() } else { format!(" ({})", comment.date) };
            out.push_str(&format!("\n**{}**{date}:\n\n{}\n", comment.author, comment.body.trim()));
        }
    }
    out
}

/// `aiwf issue list` output: a markdown table, one issue per row.
pub fn render_list(issues: &[IssueSummary], status_word: &str) -> String {
    if issues.is_empty() {
        return "No issues found.\n".to_owned();
    }
    let cell = |text: &str| dash_if_empty(text).replace('|', "\\|").replace('\n', " ");
    let mut out = format!("| Key | Title | {} | Labels |\n|---|---|---|---|\n", capitalized(status_word));
    for issue in issues {
        out.push_str(&format!(
            "| {} | {} | {} | {} |\n",
            issue.key,
            cell(&issue.title),
            cell(&issue.status),
            cell(&issue.labels.join(", "))
        ));
    }
    out
}

/// The entry of `options` whose name matches `wanted` ignoring case, or an error listing them.
pub(crate) fn pick_by_name<'a, T>(options: &'a [(String, T)], wanted: &str, what: &str) -> Result<&'a T> {
    options.iter().find(|(name, _)| name.eq_ignore_ascii_case(wanted)).map(|(_, value)| value).ok_or_else(|| {
        let names: Vec<&str> = options.iter().map(|(name, _)| name.as_str()).collect();
        anyhow::anyhow!("no {what} named '{wanted}' (available: {})", if names.is_empty() { "none".to_owned() } else { names.join(", ") })
    })
}

/// The host of a site written as `host`, `https://host` or `https://host/`, without its port.
pub(crate) fn host_of(site: &str) -> String {
    let rest = site.trim_start_matches("https://").trim_start_matches("http://");
    let host = rest.split('/').next().unwrap_or(rest);
    host.split(':').next().unwrap_or(host).to_owned()
}

/// `https://<site>` without a trailing slash, from a site written with or without its scheme.
pub(crate) fn https_base(site: &str) -> String {
    let site = site.trim_end_matches('/');
    if site.starts_with("https://") { site.to_owned() } else { format!("https://{}", site.trim_start_matches("http://")) }
}

/// The first 10 characters of an ISO-8601 timestamp: its date.
pub(crate) fn date_of(timestamp: Option<&str>) -> String {
    timestamp.and_then(|stamp| stamp.get(..10)).unwrap_or_default().to_owned()
}

fn capitalized(word: &str) -> String {
    let mut chars = word.chars();
    chars.next().map_or_else(String::new, |first| first.to_uppercase().chain(chars).collect())
}

fn dash_if_empty(text: &str) -> String {
    if text.is_empty() { "-".to_owned() } else { text.to_owned() }
}

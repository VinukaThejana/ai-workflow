//! GitHub Issues on one repo, through GitHub's REST API (`https://api.github.com`). The token is
//! `$AIWF_GITHUB_TOKEN`, else what `gh auth token` prints. Keys are `GH-<number>`.
//!
//! An issue is only open or closed, so the other "statuses" the skills use are labels:
//! `transition <KEY> open|closed` sets the state (and drops the clarification label, since the
//! wait is over), and `transition <KEY> <name>` adds the label `<name>`.

use super::http::{Http, status_of};
use super::{IssueComment, IssueSummary, IssueTracker, IssueView, KeyStyle, NewIssue, TrackerBackend, date_of};
use crate::schema::{GitHub, UserConfig};
use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Value, json};

/// The env var holding this person's GitHub token.
pub const TOKEN_ENV: &str = "AIWF_GITHUB_TOKEN";
/// GitHub's REST API.
pub const API: &str = "https://api.github.com";

impl TrackerBackend for GitHub {
    fn name(&self) -> &'static str {
        "GitHub Issues"
    }
    fn enabled(&self) -> bool {
        self.enabled
    }
    fn keys(&self) -> KeyStyle {
        KeyStyle::GitHub
    }
    fn allowed_domains(&self) -> Vec<String> {
        vec!["api.github.com".to_owned()]
    }
    fn clarification(&self) -> &str {
        &self.clarification_label
    }
    fn status_word(&self) -> &'static str {
        "state"
    }
    fn setup(&self) -> &'static str {
        "It needs a GitHub token in `$AIWF_GITHUB_TOKEN` (outside the sandbox, `gh auth token` is used when it's unset)."
    }
    fn notes(&self) -> &'static str {
        "- Keys are `GH-<issue number>` in the project's repo.\n\
         - An issue is only open or closed. `transition <KEY> open` or `closed` sets that (and removes the clarification label); any other name adds it as a label, e.g. the clarification label.\n\
         - `list --status open|closed|all` filters by state; any other name filters open issues by that label."
    }
    fn connect(&self, _user: &UserConfig) -> Result<Box<dyn IssueTracker>> {
        let token = token().ok_or_else(|| anyhow!("no GitHub token: set ${TOKEN_ENV}, or sign in with `gh auth login` (outside the sandbox)"))?;
        Ok(Box::new(GitHubClient::new(API, &token, self.clone())))
    }
}

/// `$AIWF_GITHUB_TOKEN`, else `gh auth token`'s output.
pub(crate) fn token() -> Option<String> {
    if let Some(token) = std::env::var(TOKEN_ENV).ok().filter(|token| !token.trim().is_empty()) {
        return Some(token);
    }
    let output = std::process::Command::new("gh").args(["auth", "token"]).env("GH_PROMPT_DISABLED", "1").output().ok()?;
    let token = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    (output.status.success() && !token.is_empty()).then_some(token)
}

/// An authenticated client for one repo's issues.
pub struct GitHubClient {
    http: Http,
    config: GitHub,
}

impl GitHubClient {
    /// A client for the REST API at `api`, authenticated with `token`.
    pub fn new(api: &str, token: &str, config: GitHub) -> Self {
        let headers = vec![
            ("Authorization", format!("Bearer {token}")),
            ("Accept", "application/vnd.github+json".to_owned()),
            ("X-GitHub-Api-Version", "2022-11-28".to_owned()),
            ("User-Agent", "aiwf".to_owned()),
        ];
        Self { http: Http::new("GitHub", api, headers), config }
    }

    fn issue_path(&self, key: &str) -> Result<String> {
        Ok(format!("/repos/{}/issues/{}", self.config.repo, number(key)?))
    }
}

/// The issue number in a `GH-<n>` key.
pub fn number(key: &str) -> Result<u64> {
    key.strip_prefix("GH-").and_then(|n| n.parse().ok()).ok_or_else(|| anyhow!("'{key}' isn't a GitHub issue key like 'GH-123'"))
}

impl IssueTracker for GitHubClient {
    fn doctor(&self) -> Result<String> {
        let me = self.http.get("/user", &[])?;
        let repo = self.http.get(&format!("/repos/{}", self.config.repo), &[])?;
        if repo["has_issues"].as_bool() == Some(false) {
            bail!("{} has issues turned off (Settings → General → Features → Issues)", self.config.repo);
        }
        Ok(format!("signed in as {}; repo {}", text(&me["login"]), text(&repo["full_name"])))
    }

    fn show(&self, key: &str) -> Result<IssueView> {
        let path = self.issue_path(key)?;
        let issue = self.http.get(&path, &[])?;
        let comments = self.http.get(&format!("{path}/comments"), &[("per_page", "100")])?;
        Ok(issue_view(&issue, &comments))
    }

    fn list(&self, status: Option<&str>) -> Result<Vec<IssueSummary>> {
        let query = list_query(status);
        let query: Vec<(&str, &str)> = query.iter().map(|(name, value)| (*name, value.as_str())).collect();
        let issues = self.http.get(&format!("/repos/{}/issues", self.config.repo), &query)?;
        Ok(issue_summaries(&issues))
    }

    fn comment(&self, key: &str, markdown: &str) -> Result<()> {
        self.http.send("POST", &format!("{}/comments", self.issue_path(key)?), Some(&json!({ "body": markdown })))?;
        Ok(())
    }

    fn transition(&self, key: &str, status: &str) -> Result<()> {
        let path = self.issue_path(key)?;
        let state = status.to_ascii_lowercase();
        if state == "open" || state == "closed" {
            self.http.send("PATCH", &path, Some(&json!({ "state": state })))?;
            let label = format!("{path}/labels/{}", encode_path_segment(&self.config.clarification_label));
            // The label may not be on the issue; GitHub says 404 then, which is fine.
            match self.http.send("DELETE", &label, None) {
                Err(error) if status_of(&error) != Some(404) => return Err(error),
                _ => {}
            }
        } else {
            self.http.send("POST", &format!("{path}/labels"), Some(&json!({ "labels": [status] })))?;
        }
        Ok(())
    }

    fn create(&self, issue: &NewIssue<'_>) -> Result<String> {
        if let Some(kind) = issue.issue_type {
            bail!("GitHub issues have no issue type here (got --type {kind}); use --label instead");
        }
        let created = self.http.send(
            "POST",
            &format!("/repos/{}/issues", self.config.repo),
            Some(&json!({ "title": issue.summary, "body": issue.body, "labels": issue.labels })),
        )?;
        let key = created["number"].as_u64().map(|n| format!("GH-{n}")).context("GitHub didn't return the new issue's number")?;
        if let Some(status) = issue.status {
            self.transition(&key, status).with_context(|| format!("created {key}, but couldn't set its state"))?;
        }
        Ok(key)
    }
}

/// The query for `GET /repos/{repo}/issues`: a state (`open`, `closed`, `all`), or open issues
/// with a label.
pub fn list_query(status: Option<&str>) -> Vec<(&'static str, String)> {
    let mut query = vec![("per_page", "100".to_owned())];
    match status.map(str::to_ascii_lowercase) {
        None => query.push(("state", "open".to_owned())),
        Some(state) if ["open", "closed", "all"].contains(&state.as_str()) => query.push(("state", state)),
        Some(_) => query.extend([("state", "open".to_owned()), ("labels", status.unwrap_or_default().to_owned())]),
    }
    query
}

/// The issue from `GET /repos/{repo}/issues/{n}` with its comments (oldest first, as GitHub sends them).
pub fn issue_view(issue: &Value, comments: &Value) -> IssueView {
    IssueView {
        id: None,
        key: format!("GH-{}", issue["number"].as_u64().unwrap_or_default()),
        title: text(&issue["title"]),
        kind: None,
        status: text(&issue["state"]),
        labels: label_names(&issue["labels"]),
        description: text(&issue["body"]),
        url: issue["html_url"].as_str().map(ToOwned::to_owned),
        comments: comments
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .map(|comment| IssueComment {
                author: comment["user"]["login"].as_str().unwrap_or("someone").to_owned(),
                date: date_of(comment["created_at"].as_str()),
                body: text(&comment["body"]),
            })
            .collect(),
    }
}

/// The issues from `GET /repos/{repo}/issues`, leaving out pull requests (which GitHub lists too).
pub fn issue_summaries(issues: &Value) -> Vec<IssueSummary> {
    issues
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter(|issue| issue.get("pull_request").is_none())
        .map(|issue| IssueSummary {
            key: format!("GH-{}", issue["number"].as_u64().unwrap_or_default()),
            title: text(&issue["title"]),
            status: text(&issue["state"]),
            labels: label_names(&issue["labels"]),
        })
        .collect()
}

fn label_names(labels: &Value) -> Vec<String> {
    labels
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(|label| label["name"].as_str().map(ToOwned::to_owned))
        .collect()
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

/// Percent-encodes everything but unreserved characters, for a label name in a URL path.
pub(crate) fn encode_path_segment(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => (byte as char).to_string(),
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

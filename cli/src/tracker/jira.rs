//! Jira Cloud, through its REST API v3. Credentials: the email in the personal config's
//! `jira.email` and an API token in `$AIWF_JIRA_TOKEN`.

use super::http::Http;
use super::{IssueComment, IssueSummary, IssueTracker, IssueView, KeyStyle, NewIssue, TrackerBackend, date_of, host_of, https_base};
use crate::schema::{Jira, UserConfig};
use anyhow::{Context, Result, anyhow};
use base64::Engine;
use serde_json::{Value, json};

/// The env var holding this person's Jira API token.
pub const TOKEN_ENV: &str = "AIWF_JIRA_TOKEN";

impl TrackerBackend for Jira {
    fn name(&self) -> &'static str {
        "Jira"
    }
    fn enabled(&self) -> bool {
        self.enabled
    }
    fn keys(&self) -> KeyStyle {
        KeyStyle::Prefixed
    }
    fn allowed_domains(&self) -> Vec<String> {
        vec![host_of(&self.site)]
    }
    fn clarification(&self) -> &str {
        &self.clarification_status
    }
    fn status_word(&self) -> &'static str {
        "status"
    }
    fn setup(&self) -> &'static str {
        "It needs `jira.email` in the engineer's personal config and an API token in `$AIWF_JIRA_TOKEN`."
    }
    fn notes(&self) -> &'static str {
        "- `create` takes `--type <name>` (an issue type from `jira.issueTypes`; `Task` by default).\n\
         - `transition` moves the issue along a workflow transition whose target status has that name."
    }
    fn connect(&self, user: &UserConfig) -> Result<Box<dyn IssueTracker>> {
        let email = user
            .jira
            .as_ref()
            .map(|jira| jira.email.to_string())
            .ok_or_else(|| anyhow!("no Jira email: add `jira: {{ email: you@company.com }}` to your personal config"))?;
        let token = std::env::var(TOKEN_ENV)
            .map_err(|_| anyhow!("no Jira API token: set ${TOKEN_ENV} (create one at id.atlassian.com → Security → API tokens)"))?;
        Ok(Box::new(JiraClient::new(&https_base(&self.site), &email, &token, self.clone())))
    }
}

/// An authenticated Jira Cloud client for one site and project.
pub struct JiraClient {
    http: Http,
    config: Jira,
}

impl JiraClient {
    /// A client for `base` (e.g. `https://acme.atlassian.net`), acting as `email`.
    pub fn new(base: &str, email: &str, token: &str, config: Jira) -> Self {
        let auth = format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(format!("{email}:{token}")));
        Self { http: Http::new("Jira", base, vec![("Authorization", auth)]), config }
    }
}

impl IssueTracker for JiraClient {
    fn doctor(&self) -> Result<String> {
        let me = self.http.get("/rest/api/3/myself", &[])?;
        let project = self.http.get(&format!("/rest/api/3/project/{}", self.config.project), &[])?;
        Ok(format!(
            "signed in to {} as {}; project {} ({})",
            self.config.site,
            me["displayName"].as_str().unwrap_or("unknown"),
            self.config.project,
            project["name"].as_str().unwrap_or("unnamed")
        ))
    }

    fn show(&self, key: &str) -> Result<IssueView> {
        let issue = self.http.get(&format!("/rest/api/3/issue/{key}"), &[("fields", "summary,status,issuetype,labels,description,comment")])?;
        Ok(issue_view(key, &issue))
    }

    fn list(&self, status: Option<&str>) -> Result<Vec<IssueSummary>> {
        let jql = list_jql(&self.config.project, status);
        let found = self.http.get("/rest/api/3/search/jql", &[("jql", &jql), ("fields", "summary,status,labels"), ("maxResults", "100")])?;
        Ok(found["issues"].as_array().map(|issues| issues.iter().map(issue_summary).collect()).unwrap_or_default())
    }

    fn comment(&self, key: &str, markdown: &str) -> Result<()> {
        self.http.send("POST", &format!("/rest/api/3/issue/{key}/comment"), Some(&json!({ "body": markdown_to_adf(markdown) })))?;
        Ok(())
    }

    fn transition(&self, key: &str, status: &str) -> Result<()> {
        let available = self.http.get(&format!("/rest/api/3/issue/{key}/transitions"), &[])?;
        let id = pick_transition(&available, status).ok_or_else(|| {
            anyhow!("{key} has no transition to '{status}' (available: {})", transition_targets(&available).join(", "))
        })?;
        self.http.send("POST", &format!("/rest/api/3/issue/{key}/transitions"), Some(&json!({ "transition": { "id": id } })))?;
        Ok(())
    }

    fn create(&self, issue: &NewIssue<'_>) -> Result<String> {
        let fields = json!({
            "project": { "key": self.config.project.to_string() },
            "issuetype": { "name": issue.issue_type.unwrap_or(&self.config.issue_types.task) },
            "summary": issue.summary,
            "description": markdown_to_adf(issue.body),
            "labels": issue.labels,
        });
        let created = self.http.send("POST", "/rest/api/3/issue", Some(&json!({ "fields": fields })))?;
        let key = created["key"].as_str().map(ToOwned::to_owned).context("Jira didn't return the new issue's key")?;
        // Jira creates issues in the workflow's first status; move it on if asked.
        if let Some(status) = issue.status {
            self.transition(&key, status).with_context(|| format!("created {key}, but couldn't move it"))?;
        }
        Ok(key)
    }
}

/// The JQL for the project's issues, newest first, optionally in one status.
pub fn list_jql(project: &str, status: Option<&str>) -> String {
    let quote = |text: &str| format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""));
    match status {
        Some(status) => format!("project = {} AND status = {} ORDER BY updated DESC", quote(project), quote(status)),
        None => format!("project = {} ORDER BY updated DESC", quote(project)),
    }
}

/// The issue from `GET /rest/api/3/issue/{key}`.
pub fn issue_view(key: &str, issue: &Value) -> IssueView {
    let fields = &issue["fields"];
    let comments = fields["comment"]["comments"].as_array().map(Vec::as_slice).unwrap_or_default();
    IssueView {
        id: None,
        key: key.to_owned(),
        title: text(&fields["summary"]),
        kind: fields["issuetype"]["name"].as_str().map(ToOwned::to_owned),
        status: text(&fields["status"]["name"]),
        labels: strings(&fields["labels"]),
        description: adf_to_text(&fields["description"]).trim().to_owned(),
        url: None,
        comments: comments
            .iter()
            .map(|comment| IssueComment {
                author: text(&comment["author"]["displayName"]),
                date: date_of(comment["created"].as_str()),
                body: adf_to_text(&comment["body"]).trim().to_owned(),
            })
            .collect(),
    }
}

fn issue_summary(issue: &Value) -> IssueSummary {
    let fields = &issue["fields"];
    IssueSummary { key: text(&issue["key"]), title: text(&fields["summary"]), status: text(&fields["status"]["name"]), labels: strings(&fields["labels"]) }
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

fn strings(value: &Value) -> Vec<String> {
    value.as_array().map(|all| all.iter().filter_map(Value::as_str).map(ToOwned::to_owned).collect()).unwrap_or_default()
}

/// The id of the transition whose target status is `status`, matched case-insensitively.
pub fn pick_transition(transitions: &Value, status: &str) -> Option<String> {
    transitions["transitions"].as_array()?.iter().find_map(|transition| {
        let target = transition["to"]["name"].as_str()?;
        target.eq_ignore_ascii_case(status).then(|| transition["id"].as_str().map(ToOwned::to_owned)).flatten()
    })
}

fn transition_targets(transitions: &Value) -> Vec<String> {
    transitions["transitions"]
        .as_array()
        .map(|all| all.iter().filter_map(|t| t["to"]["name"].as_str().map(ToOwned::to_owned)).collect())
        .unwrap_or_default()
}

/// Converts simple markdown (headings, `-`/`*` bullets, `1.` lists, paragraphs) to Atlassian
/// Document Format. Inline markup is sent as plain text.
pub fn markdown_to_adf(markdown: &str) -> Value {
    let text = |line: &str| json!([{ "type": "text", "text": line }]);
    let mut blocks: Vec<Value> = Vec::new();
    let mut paragraph: Vec<String> = Vec::new();
    let mut list: Option<(&str, Vec<Value>)> = None;

    let flush_paragraph = |paragraph: &mut Vec<String>, blocks: &mut Vec<Value>| {
        if !paragraph.is_empty() {
            blocks.push(json!({ "type": "paragraph", "content": text(&paragraph.join(" ")) }));
            paragraph.clear();
        }
    };
    let flush_list = |list: &mut Option<(&str, Vec<Value>)>, blocks: &mut Vec<Value>| {
        if let Some((kind, items)) = list.take() {
            blocks.push(json!({ "type": kind, "content": items }));
        }
    };

    for line in markdown.lines() {
        let trimmed = line.trim();
        let item = |content: &str| json!({ "type": "listItem", "content": [{ "type": "paragraph", "content": text(content) }] });
        let ordered = trimmed.split_once(". ").filter(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));

        if trimmed.is_empty() {
            flush_paragraph(&mut paragraph, &mut blocks);
            flush_list(&mut list, &mut blocks);
        } else if let Some(level) = (1..=6).rev().find(|n| trimmed.starts_with(&format!("{} ", "#".repeat(*n)))) {
            flush_paragraph(&mut paragraph, &mut blocks);
            flush_list(&mut list, &mut blocks);
            blocks.push(json!({ "type": "heading", "attrs": { "level": level }, "content": text(trimmed[level + 1..].trim()) }));
        } else if let Some(content) = trimmed.strip_prefix("- ").or_else(|| trimmed.strip_prefix("* ")) {
            flush_paragraph(&mut paragraph, &mut blocks);
            if list.as_ref().is_some_and(|(kind, _)| *kind != "bulletList") {
                flush_list(&mut list, &mut blocks);
            }
            list.get_or_insert(("bulletList", Vec::new())).1.push(item(content));
        } else if let Some((_, content)) = ordered {
            flush_paragraph(&mut paragraph, &mut blocks);
            if list.as_ref().is_some_and(|(kind, _)| *kind != "orderedList") {
                flush_list(&mut list, &mut blocks);
            }
            list.get_or_insert(("orderedList", Vec::new())).1.push(item(content));
        } else {
            flush_list(&mut list, &mut blocks);
            paragraph.push(trimmed.to_owned());
        }
    }
    flush_paragraph(&mut paragraph, &mut blocks);
    flush_list(&mut list, &mut blocks);
    json!({ "type": "doc", "version": 1, "content": blocks })
}

/// Flattens Atlassian Document Format to readable markdown-ish text.
pub fn adf_to_text(node: &Value) -> String {
    let children = || node["content"].as_array().map(|all| all.iter().map(adf_to_text).collect::<String>()).unwrap_or_default();
    match node["type"].as_str() {
        Some("text") => node["text"].as_str().unwrap_or_default().to_owned(),
        Some("hardBreak") => "\n".to_owned(),
        Some("mention") => node["attrs"]["text"].as_str().unwrap_or("@someone").to_owned(),
        Some("paragraph") => format!("{}\n\n", children().trim_end()),
        Some("heading") => {
            let level = node["attrs"]["level"].as_u64().unwrap_or(2) as usize;
            format!("{} {}\n\n", "#".repeat(level), children().trim())
        }
        Some("listItem") => format!("- {}\n", children().trim()),
        Some("bulletList" | "orderedList") => format!("{}\n", children()),
        Some("codeBlock") => format!("```\n{}\n```\n\n", children()),
        _ => children(),
    }
}

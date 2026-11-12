//! `aiwf jira`: the few Jira reads and writes the skills need, done deterministically.
//!
//! The skills never call Jira themselves; they run these commands, and the engineer approves
//! each write when Claude Code asks for permission. Credentials: the email in the personal
//! config's `jira.email` and an API token in `$AIWF_JIRA_TOKEN`.

use crate::schema::{UserConfig, WorkflowConfig};
use anyhow::{Context, Result, anyhow, bail};
use base64::Engine;
use serde_json::{Value, json};
use std::time::Duration;

/// The env var holding this person's Jira API token.
pub const TOKEN_ENV: &str = "AIWF_JIRA_TOKEN";

/// An authenticated Jira Cloud client for one site.
pub struct Jira {
    base: String,
    auth: String,
    agent: ureq::Agent,
}

impl Jira {
    /// Builds a client from the project's site and this person's credentials.
    pub fn connect(config: &WorkflowConfig, user: &UserConfig) -> Result<Self> {
        if !config.jira.enabled {
            bail!("Jira is off for project '{}' (jira.enabled: false in workflow.yaml)", config.project);
        }
        let email = user
            .jira
            .as_ref()
            .map(|jira| jira.email.to_string())
            .ok_or_else(|| anyhow!("no Jira email: add `jira: {{ email: you@company.com }}` to your personal config"))?;
        let token = std::env::var(TOKEN_ENV)
            .map_err(|_| anyhow!("no Jira API token: set ${TOKEN_ENV} (create one at id.atlassian.com → Security → API tokens)"))?;
        let site = config.jira.site.trim_end_matches('/');
        let base = if site.starts_with("https://") { site.to_owned() } else { format!("https://{site}") };
        let auth = format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(format!("{email}:{token}")));
        let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(30)).build();
        Ok(Self { base, auth, agent })
    }

    fn get(&self, path: &str) -> Result<Value> {
        let response = self.agent.get(&format!("{}{path}", self.base)).set("Authorization", &self.auth).call();
        read(response, path)
    }

    fn post(&self, path: &str, body: &Value) -> Result<Value> {
        let response = self
            .agent
            .post(&format!("{}{path}", self.base))
            .set("Authorization", &self.auth)
            .send_json(body.clone());
        read(response, path)
    }

    /// Who the token belongs to, for `aiwf doctor`.
    pub fn myself(&self) -> Result<String> {
        let me = self.get("/rest/api/3/myself")?;
        Ok(me["displayName"].as_str().unwrap_or("unknown").to_owned())
    }

    /// The issue as markdown: summary, type, status, labels, description and recent comments.
    pub fn show(&self, key: &str) -> Result<String> {
        let issue = self.get(&format!("/rest/api/3/issue/{key}?fields=summary,status,issuetype,labels,description,comment"))?;
        Ok(render_issue(key, &issue))
    }

    /// Adds a comment written in simple markdown.
    pub fn comment(&self, key: &str, markdown: &str) -> Result<()> {
        self.post(&format!("/rest/api/3/issue/{key}/comment"), &json!({ "body": markdown_to_adf(markdown) }))?;
        Ok(())
    }

    /// Moves the issue to the status named `status` (case-insensitive), if a transition leads there.
    pub fn transition(&self, key: &str, status: &str) -> Result<()> {
        let available = self.get(&format!("/rest/api/3/issue/{key}/transitions"))?;
        let id = pick_transition(&available, status).ok_or_else(|| {
            anyhow!("{key} has no transition to '{status}' (available: {})", transition_targets(&available).join(", "))
        })?;
        self.post(&format!("/rest/api/3/issue/{key}/transitions"), &json!({ "transition": { "id": id } }))?;
        Ok(())
    }

    /// Creates an issue in the project's Jira project and returns its key.
    pub fn create(&self, config: &WorkflowConfig, issue_type: &str, summary: &str, markdown: &str, labels: &[String]) -> Result<String> {
        let fields = json!({
            "project": { "key": config.jira.project.to_string() },
            "issuetype": { "name": issue_type },
            "summary": summary,
            "description": markdown_to_adf(markdown),
            "labels": labels,
        });
        let created = self.post("/rest/api/3/issue", &json!({ "fields": fields }))?;
        created["key"].as_str().map(ToOwned::to_owned).context("Jira didn't return the new issue's key")
    }
}

fn read(response: Result<ureq::Response, ureq::Error>, path: &str) -> Result<Value> {
    match response {
        Ok(response) if response.status() == 204 => Ok(Value::Null),
        Ok(response) => response.into_json().with_context(|| format!("Jira returned unreadable JSON for {path}")),
        Err(ureq::Error::Status(code, response)) => {
            let body = response.into_string().unwrap_or_default();
            bail!("Jira answered {code} for {path}: {}", body.chars().take(300).collect::<String>())
        }
        Err(error) => bail!("can't reach Jira ({path}): {error}"),
    }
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

fn render_issue(key: &str, issue: &Value) -> String {
    let fields = &issue["fields"];
    let text = |value: &Value| value.as_str().unwrap_or("-").to_owned();
    let labels: Vec<&str> = fields["labels"].as_array().map(|all| all.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
    let mut out = format!(
        "# {key}: {}\n\nType: {} · Status: {} · Labels: {}\n\n## Description\n\n{}\n",
        text(&fields["summary"]),
        text(&fields["issuetype"]["name"]),
        text(&fields["status"]["name"]),
        if labels.is_empty() { "-".to_owned() } else { labels.join(", ") },
        adf_to_text(&fields["description"]).trim(),
    );
    let comments = fields["comment"]["comments"].as_array().cloned().unwrap_or_default();
    if !comments.is_empty() {
        out.push_str("\n## Comments\n");
        for comment in comments.iter().rev().take(10).rev() {
            out.push_str(&format!(
                "\n**{}** ({}):\n\n{}\n",
                text(&comment["author"]["displayName"]),
                comment["created"].as_str().unwrap_or("").get(..10).unwrap_or(""),
                adf_to_text(&comment["body"]).trim()
            ));
        }
    }
    out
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

//! `docs.store: jira`: a project's documents as issues in a Jira Cloud project, one issue per
//! file, through Jira's REST API v3. Credentials: `jira.email` in the personal config and
//! `$AIWF_JIRA_TOKEN`.
//!
//! Each doc issue carries `docs.scopeLabel` (default `aiwf-doc`) plus a collection label
//! (`aiwf-architecture`, `aiwf-prd`, `aiwf-spec` or `aiwf-ticket`) so documents can share a Jira
//! project with sprint tickets without pulling sprint tickets into the docs folder.
//!
//! Markdown is stored inside an ADF `codeBlock` (`language: "markdown"`) so YAML frontmatter,
//! tables, code fences and the hidden `<!-- aiwf:path=… -->` marker round-trip losslessly.

use super::local::Collection;
use super::{DocsBackend, NewDoc, RemoteDoc, Revision, Saved};
use crate::schema::{JiraDocs, JiraProjectKey, Tracker, UserConfig, WorkflowConfig};
use crate::tracker::http::{Http, status_of};
use crate::tracker::jira::{TOKEN_ENV, adf_to_text, markdown_to_adf};
use crate::tracker::{host_of, https_base};
use anyhow::{Context, Result, anyhow};
use base64::Engine;
use serde_json::{Value, json};
use std::cell::OnceCell;

/// Names the state file: `.aiwf/jira-docs-state.json`.
pub const STORE_ID: &str = "jira";
/// Default label separating aiwf doc issues from sprint tickets in the same Jira project.
pub const DEFAULT_SCOPE_LABEL: &str = "aiwf-doc";

/// The Jira site holding the docs: `docs.site`, else the Jira tracker's site.
pub fn site(config: &WorkflowConfig) -> Option<String> {
    let docs = config.docs.jira()?;
    if let Some(site) = &docs.site {
        return Some(site.to_string());
    }
    jira_tracker_site(config)
}

/// The Jira tracker's site, from `tracker: { kind: jira }` or legacy top-level `jira:`.
pub(crate) fn jira_tracker_site(config: &WorkflowConfig) -> Option<String> {
    match &config.tracker {
        Some(Tracker::Jira(jira)) => Some(jira.site.to_string()),
        _ => config.jira.as_ref().map(|jira| jira.site.to_string()),
    }
}

/// The Jira project holding the docs: `docs.project`, else the Jira tracker's project.
pub fn project(config: &WorkflowConfig) -> Option<&JiraProjectKey> {
    let docs = config.docs.jira()?;
    docs.project.as_ref().or_else(|| match &config.tracker {
        Some(Tracker::Jira(jira)) => Some(&jira.project),
        _ => config.jira.as_ref().map(|jira| &jira.project),
    })
}

/// The issue type for newly created doc issues.
pub fn issue_type(config: &WorkflowConfig) -> String {
    if let Some(kind) = config.docs.jira().and_then(|docs| docs.issue_type.as_deref()) {
        return kind.to_owned();
    }
    match &config.tracker {
        Some(Tracker::Jira(jira)) => jira.issue_types.task.to_string(),
        _ => config.jira.as_ref().map_or_else(|| "Task".to_owned(), |jira| jira.issue_types.task.to_string()),
    }
}

/// The docs host the workspace sandbox must reach, for `store: jira`.
pub fn host(config: &WorkflowConfig) -> Option<String> {
    site(config).map(|site| host_of(&site))
}

/// A client for the project's Jira docs project, acting as `jira.email` + `$AIWF_JIRA_TOKEN`.
pub fn connect(config: &WorkflowConfig, user: &UserConfig) -> Result<JiraDocsClient> {
    let docs = config.docs.jira().context("this project's docs aren't in Jira (docs.store isn't jira)")?;
    let site = site(config).context("docs.site is required with `store: jira` unless the tracker is Jira")?;
    let project = project(config).context("docs.project is required with `store: jira` unless the tracker is Jira")?.to_string();
    let email = user
        .jira
        .as_ref()
        .map(|jira| jira.email.to_string())
        .ok_or_else(|| anyhow!("no Jira email: add `jira: {{ email: you@company.com }}` to your personal config"))?;
    let token = std::env::var(TOKEN_ENV)
        .map_err(|_| anyhow!("no Jira API token: set ${TOKEN_ENV} (create one at id.atlassian.com → Security → API tokens)"))?;
    Ok(JiraDocsClient::new(&https_base(&site), &email, &token, project, issue_type(config), docs.clone()))
}

/// An authenticated Jira Cloud docs client.
pub struct JiraDocsClient {
    http: Http,
    host: String,
    project: String,
    issue_type: String,
    config: JiraDocs,
    me: OnceCell<(String, String)>,
}

impl JiraDocsClient {
    /// A client for `base` (e.g. `https://acme.atlassian.net`), acting as `email`.
    pub fn new(base: &str, email: &str, token: &str, project: String, issue_type: String, config: JiraDocs) -> Self {
        let auth = format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(format!("{email}:{token}")));
        Self {
            http: Http::new("Jira", base, vec![("Authorization", auth)]),
            host: host_of(base),
            project,
            issue_type,
            config,
            me: OnceCell::new(),
        }
    }

    fn scope_label(&self) -> &str {
        self.config.scope_label.as_deref().unwrap_or(DEFAULT_SCOPE_LABEL)
    }

    /// `(accountId, displayName)` of the account the token belongs to.
    fn me(&self) -> Result<&(String, String)> {
        if let Some(me) = self.me.get() {
            return Ok(me);
        }
        let me = self.http.get("/rest/api/3/myself", &[])?;
        let id = me["accountId"].as_str().unwrap_or_default().to_owned();
        let name = me["displayName"].as_str().filter(|s| !s.is_empty()).unwrap_or("unknown").to_owned();
        Ok(self.me.get_or_init(|| (id, name)))
    }

    fn remote_doc(&self, issue: &Value) -> RemoteDoc {
        let fields = &issue["fields"];
        let key = issue["key"].as_str().unwrap_or_default().to_owned();
        let approved = fields["labels"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .any(|label| label.as_str().is_some_and(|name| name.eq_ignore_ascii_case(&self.config.approved_label)));
        RemoteDoc {
            id: key.clone(),
            key,
            title: fields["summary"].as_str().unwrap_or_default().to_owned(),
            body: adf_unwrap_markdown(&fields["description"]),
            approved,
            revision: None,
        }
    }

    /// Confirms the credentials and Jira project.
    pub fn doctor_check(&self) -> Result<String> {
        let (_, who) = self.me()?.clone();
        let project = self.http.get(&format!("/rest/api/3/project/{}", self.project), &[])?;
        let self_approval = if self.config.allow_self_approval { "; self-approval allowed" } else { "" };
        Ok(format!(
            "project {} ({}) on {} as {who}: scope label '{}', approval is the '{}' label{self_approval}",
            self.project,
            project["name"].as_str().unwrap_or("unnamed"),
            self.host,
            self.scope_label(),
            self.config.approved_label,
        ))
    }
}

impl DocsBackend for JiraDocsClient {
    fn id(&self) -> &'static str {
        STORE_ID
    }

    fn name(&self) -> &'static str {
        "Jira"
    }

    fn approval_name(&self) -> &str {
        &self.config.approved_label
    }

    fn doctor(&self) -> Result<String> {
        self.doctor_check()
    }

    fn list(&self) -> Result<Vec<RemoteDoc>> {
        let quote = |text: &str| format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""));
        let jql = format!("project = {} AND labels = {} ORDER BY updated DESC", quote(&self.project), quote(self.scope_label()));
        let mut docs = Vec::new();
        let mut next_token: Option<String> = None;
        loop {
            let mut query = vec![("jql", jql.as_str()), ("fields", "summary,labels,description"), ("maxResults", "100")];
            if let Some(token) = next_token.as_deref() {
                query.push(("nextPageToken", token));
            }
            let page = self.http.get("/rest/api/3/search/jql", &query)?;
            if let Some(issues) = page["issues"].as_array() {
                docs.extend(issues.iter().map(|issue| self.remote_doc(issue)));
            }
            match page["nextPageToken"].as_str().filter(|token| !token.is_empty()) {
                Some(token) => next_token = Some(token.to_owned()),
                None => break,
            }
        }
        Ok(docs)
    }

    fn fetch(&self, id: &str) -> Result<Option<RemoteDoc>> {
        match self.http.get(&format!("/rest/api/3/issue/{id}"), &[("fields", "summary,labels,description")]) {
            Ok(issue) => Ok(Some(self.remote_doc(&issue))),
            Err(error) if status_of(&error) == Some(404) => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn create(&self, doc: &NewDoc<'_>) -> Result<Saved> {
        let mut labels = vec![self.scope_label().to_owned(), collection_label(doc.collection).to_owned()];
        if let Some(draft) = &self.config.draft_label {
            labels.push(draft.to_string());
        }
        let fields = json!({
            "project": { "key": self.project },
            "issuetype": { "name": self.issue_type },
            "summary": doc.title,
            "description": adf_wrap_markdown(doc.body),
            "labels": labels,
        });
        let created = self.http.send("POST", "/rest/api/3/issue", Some(&json!({ "fields": fields })))?;
        let id = created["key"].as_str().context("Jira didn't return the new issue's key")?.to_owned();
        Ok(Saved { id, revision: None })
    }

    fn update(&self, id: &str, _base_version: Option<u64>, title: &str, body: &str) -> Result<Option<Revision>> {
        let fields = json!({
            "summary": title,
            "description": adf_wrap_markdown(body),
        });
        self.http.send("PUT", &format!("/rest/api/3/issue/{id}"), Some(&json!({ "fields": fields })))?;
        Ok(None)
    }

    fn mark_draft(&self, doc: &RemoteDoc) -> Result<()> {
        let mut ops: Vec<Value> = Vec::new();
        if doc.approved {
            ops.push(json!({ "remove": &*self.config.approved_label }));
        }
        if let Some(draft) = &self.config.draft_label {
            ops.push(json!({ "add": &**draft }));
        }
        if !ops.is_empty() {
            self.http.send("PUT", &format!("/rest/api/3/issue/{}", doc.id), Some(&json!({ "update": { "labels": ops } })))?;
        }
        Ok(())
    }

    fn comment(&self, id: &str, markdown: &str) -> Result<()> {
        self.http.send("POST", &format!("/rest/api/3/issue/{id}/comment"), Some(&json!({ "body": markdown_to_adf(markdown) })))?;
        Ok(())
    }

    /// Checks Jira's changelog to find who most recently added `approvedLabel`. Applied by the
    /// token's own account, it doesn't count unless `allowSelfApproval` is on.
    fn approval_problem(&self, doc: &RemoteDoc) -> Result<Option<String>> {
        if self.config.allow_self_approval {
            return Ok(None);
        }
        let (me, name) = self.me()?;
        let changelog = self.http.get(&format!("/rest/api/3/issue/{}/changelog", doc.id), &[("maxResults", "100")])?;
        let approved_lower = self.config.approved_label.to_ascii_lowercase();
        let applied_by = changelog["values"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .rev()
            .find_map(|entry| {
                let added = entry["items"].as_array()?.iter().any(|item| {
                    if item["field"].as_str() != Some("labels") {
                        return false;
                    }
                    let from: Vec<&str> = item["fromString"].as_str().unwrap_or_default().split_whitespace().collect();
                    let to: Vec<&str> = item["toString"].as_str().unwrap_or_default().split_whitespace().collect();
                    to.iter().any(|label| label.to_ascii_lowercase() == approved_lower)
                        && !from.iter().any(|label| label.to_ascii_lowercase() == approved_lower)
                });
                added.then(|| entry["author"]["accountId"].as_str().unwrap_or_default().to_owned())
            });
        Ok(applied_by.filter(|user| user == me).map(|_| {
            format!(
                "'{}' was applied with your own Jira account ({name}), which aiwf and the agent use; someone else must approve (or set docs.allowSelfApproval: true)",
                self.config.approved_label
            )
        }))
    }
}

fn collection_label(collection: Collection) -> &'static str {
    match collection {
        Collection::Architecture => "aiwf-architecture",
        Collection::Prds => "aiwf-prd",
        Collection::Specs => "aiwf-spec",
        Collection::Tickets => "aiwf-ticket",
    }
}

/// Wraps raw markdown verbatim in a Jira/Confluence ADF `codeBlock` (`language: "markdown"`) so
/// YAML frontmatter, tables, code fences and `<!-- aiwf:path=… -->` round-trip byte-for-byte.
pub(crate) fn adf_wrap_markdown(markdown: &str) -> Value {
    json!({
        "type": "doc",
        "version": 1,
        "content": [{
            "type": "codeBlock",
            "attrs": { "language": "markdown" },
            "content": [{ "type": "text", "text": markdown }],
        }],
    })
}

/// Extracts raw markdown from an ADF document created by [`adf_wrap_markdown`], falling back to
/// flattened ADF text if someone replaced the description with rich text.
pub(crate) fn adf_unwrap_markdown(node: &Value) -> String {
    if let Some(blocks) = node["content"].as_array() {
        let code_blocks: Vec<String> = blocks
            .iter()
            .filter(|block| block["type"].as_str() == Some("codeBlock"))
            .map(|block| {
                block["content"]
                    .as_array()
                    .map(|nodes| nodes.iter().filter_map(|n| n["text"].as_str()).collect::<String>())
                    .unwrap_or_default()
            })
            .collect();
        if code_blocks.len() == 1 && blocks.len() == 1 {
            return code_blocks.into_iter().next().unwrap_or_default();
        }
    }
    adf_to_text(node)
}

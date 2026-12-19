//! `docs.store: github`: a project's documents as GitHub Issues in a repo, one issue per file,
//! through GitHub's REST API (`https://api.github.com`). The token is `$AIWF_GITHUB_TOKEN`, else
//! `gh auth token` outside the sandbox.
//!
//! Each doc issue carries `docs.scopeLabel` (default `aiwf-doc`) plus a collection label
//! (`aiwf-architecture`, `aiwf-prd`, `aiwf-spec` or `aiwf-ticket`) so documents can live alongside
//! normal GitHub Issues without colliding. Issue bodies are native Markdown, so the hidden
//! `<!-- aiwf:path=… -->` marker round-trips directly.

use super::local::Collection;
use super::{DocsBackend, NewDoc, RemoteDoc, Revision, Saved};
use crate::schema::{GitHubDocs, GitHubRepo, Tracker, WorkflowConfig};
use crate::tracker::github::{API, TOKEN_ENV, encode_path_segment, token};
use crate::tracker::http::{Http, status_of};
use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Value, json};
use std::cell::OnceCell;

/// Names the state file: `.aiwf/github-docs-state.json`.
pub const STORE_ID: &str = "github";
/// Default label separating aiwf doc issues from normal issues in the same GitHub repo.
pub const DEFAULT_SCOPE_LABEL: &str = "aiwf-doc";

/// The GitHub repo holding the docs: `docs.repo`, else the GitHub tracker's repo.
pub fn repo(config: &WorkflowConfig) -> Option<&GitHubRepo> {
    let docs = config.docs.github()?;
    docs.repo.as_ref().or(match &config.tracker {
        Some(Tracker::GitHub(github)) => Some(&github.repo),
        _ => None,
    })
}

/// A client for the project's GitHub docs repo.
pub fn connect(config: &WorkflowConfig) -> Result<GitHubDocsClient> {
    let docs = config.docs.github().context("this project's docs aren't in GitHub Issues (docs.store isn't github)")?;
    let repo = repo(config).context("docs.repo is required with `store: github` unless `tracker.kind` is `github`")?.to_string();
    let token = token().ok_or_else(|| anyhow!("no GitHub token: set ${TOKEN_ENV}, or sign in with `gh auth login` (outside the sandbox)"))?;
    Ok(GitHubDocsClient::new(API, &token, repo, docs.clone()))
}

/// An authenticated GitHub Issues docs client.
pub struct GitHubDocsClient {
    http: Http,
    repo: String,
    config: GitHubDocs,
    me: OnceCell<String>,
}

impl GitHubDocsClient {
    /// A client for the REST API at `api`, authenticated with `token`.
    pub fn new(api: &str, token: &str, repo: String, config: GitHubDocs) -> Self {
        let headers = vec![
            ("Authorization", format!("Bearer {token}")),
            ("Accept", "application/vnd.github+json".to_owned()),
            ("X-GitHub-Api-Version", "2022-11-28".to_owned()),
            ("User-Agent", "aiwf".to_owned()),
        ];
        Self { http: Http::new("GitHub", api, headers), repo, config, me: OnceCell::new() }
    }

    fn scope_label(&self) -> &str {
        self.config.scope_label.as_deref().unwrap_or(DEFAULT_SCOPE_LABEL)
    }

    fn me(&self) -> Result<&str> {
        if let Some(me) = self.me.get() {
            return Ok(me);
        }
        let user = self.http.get("/user", &[])?;
        let login = user["login"].as_str().unwrap_or("unknown").to_owned();
        Ok(self.me.get_or_init(|| login))
    }

    fn remote_doc(&self, issue: &Value) -> RemoteDoc {
        let number = issue["number"].as_u64().unwrap_or_default();
        let approved = issue["labels"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .any(|label| label["name"].as_str().is_some_and(|name| name.eq_ignore_ascii_case(&self.config.approved_label)));
        RemoteDoc {
            id: number.to_string(),
            key: format!("GH-{number}"),
            title: issue["title"].as_str().unwrap_or_default().to_owned(),
            body: issue["body"].as_str().unwrap_or_default().to_owned(),
            approved,
            revision: None,
        }
    }

    /// Confirms the token and that the repo exists with Issues enabled.
    pub fn doctor_check(&self) -> Result<String> {
        let who = self.me()?.to_owned();
        let repo = self.http.get(&format!("/repos/{}", self.repo), &[])?;
        if repo["has_issues"].as_bool() == Some(false) {
            bail!("{} has issues turned off (Settings → General → Features → Issues)", self.repo);
        }
        let self_approval = if self.config.allow_self_approval { "; self-approval allowed" } else { "" };
        Ok(format!(
            "repo {} as {who}: scope label '{}', approval is the '{}' label{self_approval}",
            repo["full_name"].as_str().unwrap_or(&self.repo),
            self.scope_label(),
            self.config.approved_label,
        ))
    }
}

impl DocsBackend for GitHubDocsClient {
    fn id(&self) -> &'static str {
        STORE_ID
    }

    fn name(&self) -> &'static str {
        "GitHub Issues"
    }

    fn approval_name(&self) -> &str {
        &self.config.approved_label
    }

    fn doctor(&self) -> Result<String> {
        self.doctor_check()
    }

    fn list(&self) -> Result<Vec<RemoteDoc>> {
        let issues = self.http.get(
            &format!("/repos/{}/issues", self.repo),
            &[("state", "open"), ("labels", self.scope_label()), ("per_page", "100")],
        )?;
        Ok(issues
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .filter(|issue| issue.get("pull_request").is_none())
            .map(|issue| self.remote_doc(issue))
            .collect())
    }

    fn fetch(&self, id: &str) -> Result<Option<RemoteDoc>> {
        match self.http.get(&format!("/repos/{}/issues/{id}", self.repo), &[]) {
            Ok(issue) if issue["state"].as_str() == Some("closed") => Ok(None),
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
        let created = self.http.send(
            "POST",
            &format!("/repos/{}/issues", self.repo),
            Some(&json!({ "title": doc.title, "body": doc.body, "labels": labels })),
        )?;
        let id = created["number"].as_u64().context("GitHub didn't return the new issue's number")?.to_string();
        Ok(Saved { id, revision: None })
    }

    fn update(&self, id: &str, _base_version: Option<u64>, title: &str, body: &str) -> Result<Option<Revision>> {
        self.http.send("PATCH", &format!("/repos/{}/issues/{id}", self.repo), Some(&json!({ "title": title, "body": body })))?;
        Ok(None)
    }

    fn mark_draft(&self, doc: &RemoteDoc) -> Result<()> {
        let path = format!("/repos/{}/issues/{}", self.repo, doc.id);
        if doc.approved {
            let label = format!("{path}/labels/{}", encode_path_segment(&self.config.approved_label));
            match self.http.send("DELETE", &label, None) {
                Err(error) if status_of(&error) != Some(404) => return Err(error),
                _ => {}
            }
        }
        if let Some(draft) = &self.config.draft_label {
            self.http.send("POST", &format!("{path}/labels"), Some(&json!({ "labels": [&**draft] })))?;
        }
        Ok(())
    }

    fn comment(&self, id: &str, markdown: &str) -> Result<()> {
        self.http.send("POST", &format!("/repos/{}/issues/{id}/comments", self.repo), Some(&json!({ "body": markdown })))?;
        Ok(())
    }

    /// Checks issue events to find who most recently added `approvedLabel`. Applied by the
    /// token's own account, it doesn't count unless `allowSelfApproval` is on.
    fn approval_problem(&self, doc: &RemoteDoc) -> Result<Option<String>> {
        if self.config.allow_self_approval {
            return Ok(None);
        }
        let me = self.me()?.to_owned();
        let events = self.http.get(&format!("/repos/{}/issues/{}/events", self.repo, doc.id), &[("per_page", "100")])?;
        let applied_by = events
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .rev()
            .find_map(|event| {
                if event["event"].as_str() != Some("labeled") {
                    return None;
                }
                let label = event["label"]["name"].as_str()?;
                label.eq_ignore_ascii_case(&self.config.approved_label).then(|| event["actor"]["login"].as_str().unwrap_or_default().to_owned())
            });
        Ok(applied_by.filter(|login| login.eq_ignore_ascii_case(&me)).map(|_| {
            format!(
                "'{}' was applied with your own GitHub account ({me}), which aiwf and the agent use; someone else must approve (or set docs.allowSelfApproval: true)",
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

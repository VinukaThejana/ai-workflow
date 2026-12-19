//! `docs.store: confluence`: a project's documents as pages in a Confluence Cloud space, one page
//! per file, through Confluence's REST API v2 (plus v1 for labels and current user).
//!
//! Credentials: `confluence.email` (or `jira.email`) in the personal config and
//! `$AIWF_CONFLUENCE_TOKEN` (falling back to `$AIWF_JIRA_TOKEN`, since Atlassian Cloud tokens
//! cover both Jira and Confluence).
//!
//! Markdown is stored inside an ADF `codeBlock` (`representation: "atlas_doc_format"`) so YAML
//! frontmatter, tables, code fences and the hidden `<!-- aiwf:path=… -->` marker round-trip
//! losslessly.

use super::jira::{adf_unwrap_markdown, adf_wrap_markdown, jira_tracker_site};
use super::{DocsBackend, NewDoc, RemoteDoc, Revision, Saved};
use crate::schema::{ConfluenceDocs, UserConfig, WorkflowConfig};
use crate::tracker::http::{Http, status_of};
use crate::tracker::jira::{TOKEN_ENV as JIRA_TOKEN_ENV, markdown_to_adf};
use crate::tracker::{host_of, https_base};
use anyhow::{Context, Result, anyhow, bail};
use base64::Engine;
use serde_json::{Value, json};
use std::cell::OnceCell;

/// Names the state file: `.aiwf/confluence-docs-state.json`.
pub const STORE_ID: &str = "confluence";
/// Primary env var for the Confluence API token (falls back to `$AIWF_JIRA_TOKEN`).
pub const TOKEN_ENV: &str = "AIWF_CONFLUENCE_TOKEN";

/// The Atlassian site holding the Confluence space: `docs.site`, else the Jira tracker's site.
pub fn site(config: &WorkflowConfig) -> Option<String> {
    let docs = config.docs.confluence()?;
    if let Some(site) = &docs.site {
        return Some(site.to_string());
    }
    jira_tracker_site(config)
}

/// The docs host the workspace sandbox must reach, for `store: confluence`.
pub fn host(config: &WorkflowConfig) -> Option<String> {
    site(config).map(|site| host_of(&site))
}

/// A client for the project's Confluence space.
pub fn connect(config: &WorkflowConfig, user: &UserConfig) -> Result<ConfluenceDocsClient> {
    let docs = config.docs.confluence().context("this project's docs aren't in Confluence (docs.store isn't confluence)")?;
    let site = site(config).context("docs.site is required with `store: confluence` unless the tracker is Jira")?;
    let email = user
        .confluence
        .as_ref()
        .or(user.jira.as_ref())
        .map(|u| u.email.to_string())
        .ok_or_else(|| anyhow!("no Atlassian email: add `confluence: {{ email: you@company.com }}` (or `jira.email`) to your personal config"))?;
    let token = std::env::var(TOKEN_ENV)
        .ok()
        .filter(|t| !t.trim().is_empty())
        .or_else(|| std::env::var(JIRA_TOKEN_ENV).ok().filter(|t| !t.trim().is_empty()))
        .ok_or_else(|| anyhow!("no Confluence API token: set ${TOKEN_ENV} (or ${JIRA_TOKEN_ENV}) from id.atlassian.com → Security → API tokens"))?;
    Ok(ConfluenceDocsClient::new(&https_base(&site), &email, &token, docs.clone()))
}

/// An authenticated Confluence Cloud client.
pub struct ConfluenceDocsClient {
    http: Http,
    host: String,
    config: ConfluenceDocs,
    space: OnceCell<(String, String)>,
    me: OnceCell<(String, String)>,
}

impl ConfluenceDocsClient {
    /// A client for `base` (e.g. `https://acme.atlassian.net`), acting as `email`.
    pub fn new(base: &str, email: &str, token: &str, config: ConfluenceDocs) -> Self {
        let auth = format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(format!("{email}:{token}")));
        Self {
            http: Http::new("Confluence", base, vec![("Authorization", auth)]),
            host: host_of(base),
            config,
            space: OnceCell::new(),
            me: OnceCell::new(),
        }
    }

    /// `(spaceId, spaceName)` for `docs.space`.
    fn space(&self) -> Result<&(String, String)> {
        if let Some(space) = self.space.get() {
            return Ok(space);
        }
        let response = self.http.get("/wiki/api/v2/spaces", &[("keys", &*self.config.space)])?;
        let found = response["results"]
            .as_array()
            .and_then(|all| all.first())
            .ok_or_else(|| anyhow!("Confluence has no space with key '{}'", self.config.space))?;
        let id = found["id"].as_str().context("Confluence didn't return the space id")?.to_owned();
        let name = found["name"].as_str().unwrap_or(&self.config.space).to_owned();
        Ok(self.space.get_or_init(|| (id, name)))
    }

    /// `(accountId, displayName)` of the account the token belongs to.
    fn me(&self) -> Result<&(String, String)> {
        if let Some(me) = self.me.get() {
            return Ok(me);
        }
        let me = self.http.get("/wiki/rest/api/user/current", &[])?;
        let id = me["accountId"].as_str().unwrap_or_default().to_owned();
        let name = me["displayName"].as_str().filter(|s| !s.is_empty()).unwrap_or("unknown").to_owned();
        Ok(self.me.get_or_init(|| (id, name)))
    }

    fn page_labels(&self, id: &str) -> Result<Vec<(String, Option<String>)>> {
        let response = self.http.get(&format!("/wiki/api/v2/pages/{id}/labels"), &[("limit", "100")])?;
        Ok(response["results"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .filter_map(|label| {
                let name = label["name"].as_str()?.to_owned();
                let owner = label["ownerId"].as_str().or_else(|| label["createdBy"].as_str()).map(ToOwned::to_owned);
                Some((name, owner))
            })
            .collect())
    }

    fn decode_body(page: &Value) -> String {
        let raw = page["body"]["atlas_doc_format"]["value"].as_str().unwrap_or_default();
        serde_json::from_str::<Value>(raw).map(|adf| adf_unwrap_markdown(&adf)).unwrap_or_else(|_| raw.to_owned())
    }

    fn remote_doc(&self, page: &Value) -> Result<RemoteDoc> {
        let id = page["id"].as_str().unwrap_or_default().to_owned();
        let labels = self.page_labels(&id)?;
        let approved = labels.iter().any(|(name, _)| name.eq_ignore_ascii_case(&self.config.approved_label));
        Ok(RemoteDoc {
            key: format!("page:{id}"),
            id,
            title: page["title"].as_str().unwrap_or_default().to_owned(),
            body: Self::decode_body(page),
            approved,
            revision: None,
        })
    }

    fn add_label(&self, id: &str, label: &str) -> Result<()> {
        let normalized = normalize_label(label);
        self.http.send("POST", &format!("/wiki/rest/api/content/{id}/label"), Some(&json!([{ "prefix": "global", "name": normalized }])))?;
        Ok(())
    }

    fn remove_label(&self, id: &str, label: &str) -> Result<()> {
        let normalized = normalize_label(label);
        match self.http.send("DELETE", &format!("/wiki/rest/api/content/{id}/label/{normalized}"), None) {
            Err(error) if status_of(&error) == Some(404) => Ok(()),
            Err(error) => Err(error),
            Ok(_) => Ok(()),
        }
    }

    /// Confirms credentials, space and optional parent page.
    pub fn doctor_check(&self) -> Result<String> {
        let (_, who) = self.me()?.clone();
        let (_, space_name) = self.space()?.clone();
        if let Some(parent) = &self.config.parent_page_id {
            self.http
                .get(&format!("/wiki/api/v2/pages/{parent}"), &[])
                .with_context(|| format!("Confluence parent page '{parent}' (docs.parentPageId) not found"))?;
        }
        let self_approval = if self.config.allow_self_approval { "; self-approval allowed" } else { "" };
        Ok(format!(
            "space {} ({space_name}) on {} as {who}: approval is the '{}' label{self_approval}",
            self.config.space, self.host, self.config.approved_label
        ))
    }
}

impl DocsBackend for ConfluenceDocsClient {
    fn id(&self) -> &'static str {
        STORE_ID
    }

    fn name(&self) -> &'static str {
        "Confluence"
    }

    fn approval_name(&self) -> &str {
        &self.config.approved_label
    }

    fn doctor(&self) -> Result<String> {
        self.doctor_check()
    }

    fn list(&self) -> Result<Vec<RemoteDoc>> {
        let (space_id, _) = self.space()?.clone();
        let response = self.http.get(
            &format!("/wiki/api/v2/spaces/{space_id}/pages"),
            &[("body-format", "atlas_doc_format"), ("status", "current"), ("limit", "100")],
        )?;
        let pages = response["results"].as_array().map(Vec::as_slice).unwrap_or_default();
        pages.iter().map(|page| self.remote_doc(page)).collect()
    }

    fn fetch(&self, id: &str) -> Result<Option<RemoteDoc>> {
        match self.http.get(&format!("/wiki/api/v2/pages/{id}"), &[("body-format", "atlas_doc_format")]) {
            Ok(page) if page["status"].as_str() != Some("current") => Ok(None),
            Ok(page) => Ok(Some(self.remote_doc(&page)?)),
            Err(error) if status_of(&error) == Some(404) => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn create(&self, doc: &NewDoc<'_>) -> Result<Saved> {
        let (space_id, _) = self.space()?.clone();
        let adf = serde_json::to_string(&adf_wrap_markdown(doc.body))?;
        let mut payload = json!({
            "spaceId": space_id,
            "status": "current",
            "title": doc.title,
            "body": { "representation": "atlas_doc_format", "value": adf },
        });
        if let Some(parent) = doc.parent.or(self.config.parent_page_id.as_deref()) {
            payload["parentId"] = json!(parent);
        }
        let created = self.http.send("POST", "/wiki/api/v2/pages", Some(&payload))?;
        let id = created["id"].as_str().context("Confluence didn't return the new page's id")?.to_owned();
        if let Some(draft) = &self.config.draft_label {
            self.add_label(&id, draft)?;
        }
        Ok(Saved { id, revision: None })
    }

    fn update(&self, id: &str, _base_version: Option<u64>, title: &str, body: &str) -> Result<Option<Revision>> {
        let current = self.http.get(&format!("/wiki/api/v2/pages/{id}"), &[])?;
        let version = current["version"]["number"].as_u64().ok_or_else(|| anyhow!("Confluence didn't return page {id}'s version number"))?;
        let adf = serde_json::to_string(&adf_wrap_markdown(body))?;
        let payload = json!({
            "id": id,
            "status": "current",
            "title": title,
            "body": { "representation": "atlas_doc_format", "value": adf },
            "version": { "number": version + 1, "message": "Updated by aiwf" },
        });
        let updated = self.http.send("PUT", &format!("/wiki/api/v2/pages/{id}"), Some(&payload))?;
        if updated["id"].is_null() {
            bail!("Confluence didn't confirm the update to page {id}");
        }
        Ok(None)
    }

    fn mark_draft(&self, doc: &RemoteDoc) -> Result<()> {
        if doc.approved {
            self.remove_label(&doc.id, &self.config.approved_label)?;
        }
        if let Some(draft) = &self.config.draft_label {
            self.add_label(&doc.id, draft)?;
        }
        Ok(())
    }

    fn comment(&self, id: &str, markdown: &str) -> Result<()> {
        let adf = serde_json::to_string(&markdown_to_adf(markdown))?;
        let payload = json!({
            "pageId": id,
            "body": { "representation": "atlas_doc_format", "value": adf },
        });
        self.http.send("POST", "/wiki/api/v2/footer-comments", Some(&payload))?;
        Ok(())
    }

    fn approval_problem(&self, doc: &RemoteDoc) -> Result<Option<String>> {
        if self.config.allow_self_approval {
            return Ok(None);
        }
        let (me, name) = self.me()?;
        let labels = self.page_labels(&doc.id)?;
        let self_applied = labels.iter().any(|(label, owner)| {
            label.eq_ignore_ascii_case(&self.config.approved_label) && owner.as_deref() == Some(me.as_str())
        });
        Ok(self_applied.then(|| {
            format!(
                "'{}' was applied with your own Atlassian account ({name}), which aiwf and the agent use; someone else must approve (or set docs.allowSelfApproval: true)",
                self.config.approved_label
            )
        }))
    }
}

/// Confluence page labels are lowercase without spaces.
fn normalize_label(label: &str) -> String {
    label.trim().to_ascii_lowercase().replace(' ', "-")
}

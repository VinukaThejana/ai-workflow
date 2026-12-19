//! `docs.store: linear`: a project's documents as issues in a Linear team, one issue per file,
//! through Linear's GraphQL API (`https://api.linear.app/graphql`) with `$AIWF_LINEAR_TOKEN`.
//!
//! Each doc issue carries `docs.scopeLabel` (default `aiwf-doc`) so documents can share a Linear
//! team with sprint issues without pulling sprint issues into the docs folder. Ticket issues are
//! created as sub-issues of their spec's issue. Linear descriptions are native Markdown, so the
//! hidden `<!-- aiwf:path=… -->` marker round-trips directly.

use super::{DocsBackend, NewDoc, RemoteDoc, Revision, Saved};
use crate::schema::{LinearDocs, TeamKey, Tracker, WorkflowConfig};
use crate::tracker::http::Http;
use crate::tracker::linear::{ENDPOINT, TOKEN_ENV};
use crate::tracker::pick_by_name;
use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Value, json};
use std::cell::OnceCell;

/// Names the state file: `.aiwf/linear-docs-state.json`.
pub const STORE_ID: &str = "linear";
/// Default label separating aiwf doc issues from sprint issues in the same Linear team.
pub const DEFAULT_SCOPE_LABEL: &str = "aiwf-doc";

/// The Linear team key holding the docs: `docs.team`, else the Linear tracker's team.
pub fn team(config: &WorkflowConfig) -> Option<&TeamKey> {
    let docs = config.docs.linear()?;
    docs.team.as_ref().or(match &config.tracker {
        Some(Tracker::Linear(linear)) => Some(&linear.team),
        _ => None,
    })
}

/// A client for the project's Linear docs team, acting as the owner of `$AIWF_LINEAR_TOKEN`.
pub fn connect(config: &WorkflowConfig) -> Result<LinearDocsClient> {
    let docs = config.docs.linear().context("this project's docs aren't in Linear (docs.store isn't linear)")?;
    let team = team(config).context("docs.team is required with `store: linear` unless `tracker.kind` is `linear`")?.to_string();
    let token = std::env::var(TOKEN_ENV)
        .map_err(|_| anyhow!("no Linear API key: set ${TOKEN_ENV} (create one in Linear → Settings → Security & access → API keys)"))?;
    Ok(LinearDocsClient::new(ENDPOINT, &token, team, docs.clone()))
}

struct Team {
    id: String,
    name: String,
    states: Vec<(String, String)>,
    labels: Vec<(String, String)>,
}

/// An authenticated Linear docs client.
pub struct LinearDocsClient {
    http: Http,
    team_key: String,
    config: LinearDocs,
    team: OnceCell<Team>,
    me: OnceCell<(String, String)>,
}

const TEAM_QUERY: &str = "query($key: String!) {
  teams(filter: { key: { eq: $key } }) { nodes { id name states { nodes { id name } } labels { nodes { id name } } } }
  issueLabels(first: 250, filter: { team: { null: true } }) { nodes { id name } }
}";

const LIST_QUERY: &str = "query($filter: IssueFilter) {
  issues(first: 100, orderBy: updatedAt, filter: $filter) {
    nodes { id identifier title description labels { nodes { id name } } }
  }
}";

const FETCH_QUERY: &str = "query($id: String!) {
  issue(id: $id) {
    id identifier title description archivedAt trashed
    labels { nodes { id name } }
  }
}";

const HISTORY_QUERY: &str = "query($id: String!) {
  issue(id: $id) {
    history(first: 50) {
      nodes { addedLabelIds actor { id name } }
    }
  }
}";

impl LinearDocsClient {
    /// A client for the GraphQL `endpoint`, authenticated with `token`.
    pub fn new(endpoint: &str, token: &str, team_key: String, config: LinearDocs) -> Self {
        let auth = if token.starts_with("lin_api_") { token.to_owned() } else { format!("Bearer {token}") };
        Self {
            http: Http::new("Linear", endpoint, vec![("Authorization", auth)]),
            team_key,
            config,
            team: OnceCell::new(),
            me: OnceCell::new(),
        }
    }

    fn scope_label(&self) -> &str {
        self.config.scope_label.as_deref().unwrap_or(DEFAULT_SCOPE_LABEL)
    }

    fn graphql(&self, query: &str, variables: Value) -> Result<Value> {
        let answer = self.http.send("POST", "", Some(&json!({ "query": query, "variables": variables })))?;
        if let Some(errors) = answer["errors"].as_array().filter(|errors| !errors.is_empty()) {
            let messages: Vec<&str> = errors.iter().filter_map(|error| error["message"].as_str()).collect();
            bail!("Linear refused the request: {}", messages.join("; "));
        }
        Ok(answer["data"].clone())
    }

    fn team(&self) -> Result<&Team> {
        if let Some(team) = self.team.get() {
            return Ok(team);
        }
        let data = self.graphql(TEAM_QUERY, json!({ "key": self.team_key }))?;
        let team = data["teams"]["nodes"].get(0).ok_or_else(|| anyhow!("Linear has no team with key {}", self.team_key))?;
        let mut labels = named_ids(&team["labels"]["nodes"]);
        labels.extend(named_ids(&data["issueLabels"]["nodes"]));
        let loaded = Team {
            id: text(&team["id"]),
            name: text(&team["name"]),
            states: named_ids(&team["states"]["nodes"]),
            labels,
        };
        Ok(self.team.get_or_init(|| loaded))
    }

    fn me(&self) -> Result<&(String, String)> {
        if let Some(me) = self.me.get() {
            return Ok(me);
        }
        let data = self.graphql("query { viewer { id name email } }", json!({}))?;
        let viewer = &data["viewer"];
        let id = text(&viewer["id"]);
        let name = viewer["name"].as_str().filter(|s| !s.is_empty()).or_else(|| viewer["email"].as_str()).unwrap_or("unknown").to_owned();
        Ok(self.me.get_or_init(|| (id, name)))
    }

    fn label_id(&self, name: &str, field: &str) -> Result<String> {
        pick_by_name(&self.team()?.labels, name, &format!("label in Linear team {} for docs.{field}", self.team_key)).cloned()
    }

    fn remote_doc(&self, issue: &Value) -> RemoteDoc {
        let approved = issue["labels"]["nodes"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .any(|label| label["name"].as_str().is_some_and(|name| name.eq_ignore_ascii_case(&self.config.approved_label)));
        RemoteDoc {
            id: text(&issue["id"]),
            key: text(&issue["identifier"]),
            title: text(&issue["title"]),
            body: text(&issue["description"]),
            approved,
            revision: None,
        }
    }

    /// Confirms the token, team, configured state and all required labels.
    pub fn doctor_check(&self) -> Result<String> {
        let (_, who) = self.me()?.clone();
        let team = self.team()?;
        let has = |items: &[(String, String)], wanted: &str| items.iter().any(|(name, _)| name.eq_ignore_ascii_case(wanted));
        let mut missing = Vec::new();
        for (field, label) in [
            ("scopeLabel", self.scope_label()),
            ("approvedLabel", &*self.config.approved_label),
        ] {
            if !has(&team.labels, label) {
                missing.push(format!("label '{label}' (docs.{field})"));
            }
        }
        if let Some(draft) = &self.config.draft_label
            && !has(&team.labels, draft)
        {
            missing.push(format!("label '{draft}' (docs.draftLabel)"));
        }
        if let Some(state) = &self.config.state
            && !has(&team.states, state)
        {
            missing.push(format!("state '{state}' (docs.state)"));
        }
        if !missing.is_empty() {
            bail!(
                "Linear team {} ({}) is missing {}. Create them in Linear, or update aiwf.yaml's docs: block",
                self.team_key,
                team.name,
                missing.join(", "),
            );
        }
        let self_approval = if self.config.allow_self_approval { "; self-approval allowed" } else { "" };
        Ok(format!(
            "team {} ({}) as {who}: scope label '{}', approval is the '{}' label{self_approval}",
            self.team_key,
            team.name,
            self.scope_label(),
            self.config.approved_label,
        ))
    }
}

impl DocsBackend for LinearDocsClient {
    fn id(&self) -> &'static str {
        STORE_ID
    }

    fn name(&self) -> &'static str {
        "Linear"
    }

    fn approval_name(&self) -> &str {
        &self.config.approved_label
    }

    fn doctor(&self) -> Result<String> {
        self.doctor_check()
    }

    fn list(&self) -> Result<Vec<RemoteDoc>> {
        let filter = json!({
            "team": { "key": { "eq": self.team_key } },
            "labels": { "name": { "eqIgnoreCase": self.scope_label() } },
        });
        let data = self.graphql(LIST_QUERY, json!({ "filter": filter }))?;
        Ok(data["issues"]["nodes"]
            .as_array()
            .map(|nodes| nodes.iter().map(|node| self.remote_doc(node)).collect())
            .unwrap_or_default())
    }

    fn fetch(&self, id: &str) -> Result<Option<RemoteDoc>> {
        let data = self.graphql(FETCH_QUERY, json!({ "id": id }))?;
        let issue = &data["issue"];
        if issue.is_null() || issue["archivedAt"].is_string() || issue["trashed"].as_bool() == Some(true) {
            return Ok(None);
        }
        Ok(Some(self.remote_doc(issue)))
    }

    fn create(&self, doc: &NewDoc<'_>) -> Result<Saved> {
        let team = self.team()?;
        let mut label_ids = vec![self.label_id(self.scope_label(), "scopeLabel")?];
        if let Some(draft) = &self.config.draft_label {
            label_ids.push(self.label_id(draft, "draftLabel")?);
        }
        let mut input = json!({
            "teamId": team.id,
            "title": doc.title,
            "description": doc.body,
            "labelIds": label_ids,
        });
        if let Some(state) = &self.config.state {
            input["stateId"] = json!(pick_by_name(&team.states, state, "workflow state in the team for docs.state")?);
        }
        if let Some(parent) = doc.parent {
            input["parentId"] = json!(parent);
        }
        let data = self.graphql(
            "mutation($input: IssueCreateInput!) { issueCreate(input: $input) { success issue { id } } }",
            json!({ "input": input }),
        )?;
        succeeded(&data["issueCreate"], "create the doc issue")?;
        let id = data["issueCreate"]["issue"]["id"].as_str().context("Linear didn't return the new issue's id")?.to_owned();
        Ok(Saved { id, revision: None })
    }

    fn update(&self, id: &str, _base_version: Option<u64>, title: &str, body: &str) -> Result<Option<Revision>> {
        let data = self.graphql(
            "mutation($id: String!, $input: IssueUpdateInput!) { issueUpdate(id: $id, input: $input) { success } }",
            json!({ "id": id, "input": { "title": title, "description": body } }),
        )?;
        succeeded(&data["issueUpdate"], "update the doc issue")?;
        Ok(None)
    }

    fn mark_draft(&self, doc: &RemoteDoc) -> Result<()> {
        let data = self.graphql("query($id: String!) { issue(id: $id) { labels { nodes { id name } } } }", json!({ "id": doc.id }))?;
        let mut ids: Vec<String> = data["issue"]["labels"]["nodes"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .filter_map(|label| {
                let name = label["name"].as_str()?;
                (!name.eq_ignore_ascii_case(&self.config.approved_label)).then(|| label["id"].as_str().map(ToOwned::to_owned)).flatten()
            })
            .collect();
        if let Some(draft) = &self.config.draft_label {
            let draft_id = self.label_id(draft, "draftLabel")?;
            if !ids.contains(&draft_id) {
                ids.push(draft_id);
            }
        }
        let updated = self.graphql(
            "mutation($id: String!, $input: IssueUpdateInput!) { issueUpdate(id: $id, input: $input) { success } }",
            json!({ "id": doc.id, "input": { "labelIds": ids } }),
        )?;
        succeeded(&updated["issueUpdate"], "update labels on the doc issue")
    }

    fn comment(&self, id: &str, markdown: &str) -> Result<()> {
        let data = self.graphql(
            "mutation($input: CommentCreateInput!) { commentCreate(input: $input) { success } }",
            json!({ "input": { "issueId": id, "body": markdown } }),
        )?;
        succeeded(&data["commentCreate"], "add the comment")
    }

    fn approval_problem(&self, doc: &RemoteDoc) -> Result<Option<String>> {
        if self.config.allow_self_approval {
            return Ok(None);
        }
        let (me, name) = self.me()?;
        let approved_id = self.label_id(&self.config.approved_label, "approvedLabel")?;
        let data = self.graphql(HISTORY_QUERY, json!({ "id": doc.id }))?;
        let applied_by = data["issue"]["history"]["nodes"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .find_map(|node| {
                let added = node["addedLabelIds"].as_array()?;
                added.iter().any(|id| id.as_str() == Some(approved_id.as_str())).then(|| text(&node["actor"]["id"]))
            });
        Ok(applied_by.filter(|user| user == me).map(|_| {
            format!(
                "'{}' was applied with your own Linear account ({name}), which aiwf and the agent use; someone else must approve (or set docs.allowSelfApproval: true)",
                self.config.approved_label
            )
        }))
    }
}

fn succeeded(payload: &Value, action: &str) -> Result<()> {
    if payload["success"].as_bool() == Some(true) { Ok(()) } else { bail!("Linear didn't {action}") }
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

fn named_ids(nodes: &Value) -> Vec<(String, String)> {
    nodes
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(|node| Some((node["name"].as_str()?.to_owned(), node["id"].as_str()?.to_owned())))
        .collect()
}

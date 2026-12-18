//! A Linear team, through Linear's GraphQL API (`https://api.linear.app/graphql`). The token is
//! `$AIWF_LINEAR_TOKEN`: a personal API key (`lin_api_…`, sent as is) or an OAuth token (sent as
//! `Bearer`). An issue's status is its workflow state, and keys look like `ENG-123`.

use super::http::Http;
use super::{IssueComment, IssueSummary, IssueTracker, IssueView, KeyStyle, NewIssue, TrackerBackend, date_of, pick_by_name};
use crate::schema::{Linear, UserConfig};
use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Value, json};

/// The env var holding this person's Linear API key.
pub const TOKEN_ENV: &str = "AIWF_LINEAR_TOKEN";
/// Linear's GraphQL endpoint.
pub const ENDPOINT: &str = "https://api.linear.app/graphql";

impl TrackerBackend for Linear {
    fn name(&self) -> &'static str {
        "Linear"
    }
    fn enabled(&self) -> bool {
        self.enabled
    }
    fn keys(&self) -> KeyStyle {
        KeyStyle::Prefixed
    }
    fn allowed_domains(&self) -> Vec<String> {
        vec!["api.linear.app".to_owned()]
    }
    fn clarification(&self) -> &str {
        &self.clarification_state
    }
    fn status_word(&self) -> &'static str {
        "state"
    }
    fn setup(&self) -> &'static str {
        "It needs a Linear API key in `$AIWF_LINEAR_TOKEN`."
    }
    fn notes(&self) -> &'static str {
        "- `transition` moves the issue to the workflow state with that name in its team.\n\
         - `create` uses the team's default state unless `--status <state>` names another; `--label` must name a label the team or workspace already has."
    }
    fn connect(&self, _user: &UserConfig) -> Result<Box<dyn IssueTracker>> {
        let token = std::env::var(TOKEN_ENV).map_err(|_| anyhow!("no Linear API key: set ${TOKEN_ENV} (create one in Linear → Settings → Security & access → API keys)"))?;
        Ok(Box::new(LinearClient::new(ENDPOINT, &token, self.clone())))
    }
}

/// An authenticated client for one Linear team.
pub struct LinearClient {
    http: Http,
    config: Linear,
}

impl LinearClient {
    /// A client for the GraphQL `endpoint`, authenticated with `token`.
    pub fn new(endpoint: &str, token: &str, config: Linear) -> Self {
        let auth = if token.starts_with("lin_api_") { token.to_owned() } else { format!("Bearer {token}") };
        Self { http: Http::new("Linear", endpoint, vec![("Authorization", auth)]), config }
    }

    /// Runs a GraphQL operation and returns its `data`. GraphQL reports failures in `errors`,
    /// often with a 200 status.
    fn graphql(&self, query: &str, variables: Value) -> Result<Value> {
        let answer = self.http.send("POST", "", Some(&json!({ "query": query, "variables": variables })))?;
        if let Some(errors) = answer["errors"].as_array().filter(|errors| !errors.is_empty()) {
            let messages: Vec<&str> = errors.iter().filter_map(|error| error["message"].as_str()).collect();
            bail!("Linear refused the request: {}", messages.join("; "));
        }
        Ok(answer["data"].clone())
    }

    /// The team's id, workflow states and labels (the team's own and the workspace's).
    fn team(&self) -> Result<Team> {
        let data = self.graphql(TEAM_QUERY, json!({ "key": self.config.team.to_string() }))?;
        let team = data["teams"]["nodes"].get(0).ok_or_else(|| anyhow!("Linear has no team with key {}", self.config.team))?;
        let mut labels = named_ids(&team["labels"]["nodes"]);
        labels.extend(named_ids(&data["issueLabels"]["nodes"]));
        Ok(Team { id: text(&team["id"]), name: text(&team["name"]), states: named_ids(&team["states"]["nodes"]), labels })
    }

    /// The issue's internal id: mutations take it rather than the `ENG-123` key.
    fn issue_id(&self, key: &str) -> Result<String> {
        let data = self.graphql("query($id: String!) { issue(id: $id) { id } }", json!({ "id": key }))?;
        data["issue"]["id"].as_str().map(ToOwned::to_owned).ok_or_else(|| anyhow!("Linear has no issue {key}"))
    }
}

struct Team {
    id: String,
    name: String,
    states: Vec<(String, String)>,
    labels: Vec<(String, String)>,
}

const TEAM_QUERY: &str = "query($key: String!) {
  teams(filter: { key: { eq: $key } }) { nodes { id name states { nodes { id name } } labels { nodes { id name } } } }
  issueLabels(first: 250, filter: { team: { null: true } }) { nodes { id name } }
}";

const ISSUE_QUERY: &str = "query($id: String!) {
  issue(id: $id) {
    identifier title description url
    state { name }
    labels { nodes { name } }
    comments(first: 100) { nodes { body createdAt user { name } } }
  }
}";

const LIST_QUERY: &str = "query($filter: IssueFilter) {
  issues(first: 100, orderBy: updatedAt, filter: $filter) {
    nodes { identifier title state { name } labels { nodes { name } } }
  }
}";

impl IssueTracker for LinearClient {
    fn doctor(&self) -> Result<String> {
        let me = self.graphql("query { viewer { name email } }", json!({}))?;
        let team = self.team()?;
        if let Some(state) = &self.config.default_state {
            pick_by_name(&team.states, state, "workflow state in the team for linear.defaultState")?;
        }
        pick_by_name(&team.states, &self.config.clarification_state, "workflow state in the team for linear.clarificationState")?;
        Ok(format!("signed in as {}; team {} ({})", text(&me["viewer"]["name"]), self.config.team, team.name))
    }

    fn show(&self, key: &str) -> Result<IssueView> {
        let data = self.graphql(ISSUE_QUERY, json!({ "id": key }))?;
        if data["issue"].is_null() {
            bail!("Linear has no issue {key}");
        }
        Ok(issue_view(&data["issue"]))
    }

    fn list(&self, status: Option<&str>) -> Result<Vec<IssueSummary>> {
        let data = self.graphql(LIST_QUERY, json!({ "filter": list_filter(&self.config.team, status) }))?;
        Ok(data["issues"]["nodes"].as_array().map(|nodes| nodes.iter().map(issue_summary).collect()).unwrap_or_default())
    }

    fn comment(&self, key: &str, markdown: &str) -> Result<()> {
        let id = self.issue_id(key)?;
        let data = self.graphql(
            "mutation($input: CommentCreateInput!) { commentCreate(input: $input) { success } }",
            json!({ "input": { "issueId": id, "body": markdown } }),
        )?;
        succeeded(&data["commentCreate"], "add the comment")
    }

    fn transition(&self, key: &str, status: &str) -> Result<()> {
        let data = self.graphql(
            "query($id: String!) { issue(id: $id) { id team { states { nodes { id name } } } } }",
            json!({ "id": key }),
        )?;
        let issue = &data["issue"];
        let id = issue["id"].as_str().ok_or_else(|| anyhow!("Linear has no issue {key}"))?;
        let states = named_ids(&issue["team"]["states"]["nodes"]);
        let state = pick_by_name(&states, status, "workflow state in the issue's team")?;
        let data = self.graphql(
            "mutation($id: String!, $input: IssueUpdateInput!) { issueUpdate(id: $id, input: $input) { success } }",
            json!({ "id": id, "input": { "stateId": state } }),
        )?;
        succeeded(&data["issueUpdate"], "move the issue")
    }

    fn create(&self, issue: &NewIssue<'_>) -> Result<String> {
        if let Some(kind) = issue.issue_type {
            bail!("Linear issues have no issue type (got --type {kind}); use --label instead");
        }
        let team = self.team()?;
        let mut input = json!({ "teamId": team.id, "title": issue.summary, "description": issue.body });
        if let Some(state) = issue.status.or(self.config.default_state.as_deref()) {
            input["stateId"] = json!(pick_by_name(&team.states, state, "workflow state in the team")?);
        }
        if !issue.labels.is_empty() {
            let ids = issue
                .labels
                .iter()
                .map(|label| pick_by_name(&team.labels, label, "label in the team or workspace").cloned())
                .collect::<Result<Vec<String>>>()?;
            input["labelIds"] = json!(ids);
        }
        let data = self.graphql(
            "mutation($input: IssueCreateInput!) { issueCreate(input: $input) { success issue { identifier } } }",
            json!({ "input": input }),
        )?;
        succeeded(&data["issueCreate"], "create the issue")?;
        data["issueCreate"]["issue"]["identifier"].as_str().map(ToOwned::to_owned).context("Linear didn't return the new issue's key")
    }
}

/// The `IssueFilter` for the team's issues, optionally in one workflow state.
pub fn list_filter(team: &str, status: Option<&str>) -> Value {
    let mut filter = json!({ "team": { "key": { "eq": team } } });
    if let Some(status) = status {
        filter["state"] = json!({ "name": { "eqIgnoreCase": status } });
    }
    filter
}

/// The issue from the `issue` query, comments oldest first.
pub fn issue_view(issue: &Value) -> IssueView {
    let mut comments: Vec<(String, IssueComment)> = issue["comments"]["nodes"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .map(|comment| {
            let created = text(&comment["createdAt"]);
            let author = comment["user"]["name"].as_str().unwrap_or("someone").to_owned();
            let body = text(&comment["body"]);
            (created.clone(), IssueComment { author, date: date_of(Some(&created)), body })
        })
        .collect();
    comments.sort_by(|a, b| a.0.cmp(&b.0));
    IssueView {
        id: None,
        key: text(&issue["identifier"]),
        title: text(&issue["title"]),
        kind: None,
        status: text(&issue["state"]["name"]),
        labels: names(&issue["labels"]["nodes"]),
        description: text(&issue["description"]),
        url: issue["url"].as_str().map(ToOwned::to_owned),
        comments: comments.into_iter().map(|(_, comment)| comment).collect(),
    }
}

fn issue_summary(issue: &Value) -> IssueSummary {
    IssueSummary {
        key: text(&issue["identifier"]),
        title: text(&issue["title"]),
        status: text(&issue["state"]["name"]),
        labels: names(&issue["labels"]["nodes"]),
    }
}

fn succeeded(payload: &Value, action: &str) -> Result<()> {
    if payload["success"].as_bool() == Some(true) { Ok(()) } else { bail!("Linear didn't {action}") }
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

fn names(nodes: &Value) -> Vec<String> {
    nodes.as_array().map(Vec::as_slice).unwrap_or_default().iter().filter_map(|item| item["name"].as_str().map(ToOwned::to_owned)).collect()
}

/// `[{ id, name }…]` as `(name, id)` pairs.
fn named_ids(nodes: &Value) -> Vec<(String, String)> {
    nodes
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(|node| Some((node["name"].as_str()?.to_owned(), node["id"].as_str()?.to_owned())))
        .collect()
}

//! A Kan board, through Kan's REST API v1 (`<site>/api/v1`, OpenAPI at `/api/v1/openapi.json`).
//! Auth is `Authorization: Bearer $AIWF_KAN_TOKEN`. A card's list is its status, and keys are
//! card public ids.

use super::http::Http;
use super::{IssueComment, IssueSummary, IssueTracker, IssueView, KeyStyle, NewIssue, TrackerBackend, date_of, host_of, https_base, pick_by_name};
use crate::schema::{Kan, UserConfig};
use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Value, json};
use std::collections::HashSet;

/// The env var holding this person's Kan API key.
pub const TOKEN_ENV: &str = "AIWF_KAN_TOKEN";

impl TrackerBackend for Kan {
    fn name(&self) -> &'static str {
        "Kan"
    }
    fn enabled(&self) -> bool {
        self.enabled
    }
    fn keys(&self) -> KeyStyle {
        KeyStyle::KanCard
    }
    fn allowed_domains(&self) -> Vec<String> {
        vec![host_of(&self.site)]
    }
    fn clarification(&self) -> &str {
        &self.clarification_list
    }
    fn status_word(&self) -> &'static str {
        "list"
    }
    fn setup(&self) -> &'static str {
        "It needs a Kan API key in `$AIWF_KAN_TOKEN`."
    }
    fn notes(&self) -> &'static str {
        "- A card's key is its public id, the last part of its URL (`…/cards/<id>`); `list` prints them.\n\
         - A card's status is the list it's in: `transition` moves it to the list with that name on the board.\n\
         - `create` puts the card in the board's default list unless `--status <list>` names another; `--label` must name a label the board already has."
    }
    fn connect(&self, _user: &UserConfig) -> Result<Box<dyn IssueTracker>> {
        let token = std::env::var(TOKEN_ENV).map_err(|_| anyhow!("no Kan API key: set ${TOKEN_ENV} (create one in Kan's settings → API keys)"))?;
        Ok(Box::new(KanClient::new(&format!("{}/api/v1", https_base(&self.site)), &token, self.clone())))
    }
}

/// An authenticated client for one Kan board.
pub struct KanClient {
    http: Http,
    config: Kan,
}

/// A board's lists and labels, as `(name, public id)`.
struct Board {
    name: String,
    lists: Vec<(String, String)>,
    labels: Vec<(String, String)>,
}

impl KanClient {
    /// A client for `api` (e.g. `https://kan.example.com/api/v1`), authenticated with `token`.
    pub fn new(api: &str, token: &str, config: Kan) -> Self {
        Self { http: Http::new("Kan", api, vec![("Authorization", format!("Bearer {token}"))]), config }
    }

    fn board(&self) -> Result<Board> {
        let board = self.http.get(&format!("/boards/{}", self.config.board), &[])?;
        Ok(Board { name: text(&board["name"]), lists: named_ids(&board["lists"]), labels: named_ids(&board["labels"]) })
    }
}

impl IssueTracker for KanClient {
    fn doctor(&self) -> Result<String> {
        let me = self.http.get("/users/me", &[])?;
        let who = me["name"].as_str().filter(|name| !name.is_empty()).or_else(|| me["email"].as_str()).unwrap_or("unknown");
        let board = self.board()?;
        pick_by_name(&board.lists, &self.config.default_list, "list on the board for kan.defaultList")?;
        pick_by_name(&board.lists, &self.config.clarification_list, "list on the board for kan.clarificationList")?;
        Ok(format!("signed in to {} as {who}; board '{}' ({} lists)", host_of(&self.config.site), board.name, board.lists.len()))
    }

    fn show(&self, key: &str) -> Result<IssueView> {
        let card = self.http.get(&format!("/cards/{key}"), &[])?;
        let activities = self.http.get(&format!("/cards/{key}/activities"), &[("limit", "100"), ("order", "newest")])?;
        Ok(card_view(&card, &activities))
    }

    fn list(&self, status: Option<&str>) -> Result<Vec<IssueSummary>> {
        let list_id = match status {
            Some(name) => Some(pick_by_name(&self.board()?.lists, name, "list on the board")?.clone()),
            None => None,
        };
        let mut query = vec![("limit", "500")];
        if let Some(id) = &list_id {
            query.push(("listPublicIds", id));
        }
        let cards = self.http.get(&format!("/boards/{}/cards", self.config.board), &query)?;
        Ok(card_summaries(&cards))
    }

    fn comment(&self, key: &str, markdown: &str) -> Result<()> {
        self.http.send("POST", &format!("/cards/{key}/comments"), Some(&json!({ "comment": markdown })))?;
        Ok(())
    }

    fn transition(&self, key: &str, status: &str) -> Result<()> {
        // A card carries its board's lists, so its own board decides, wherever it lives.
        let card = self.http.get(&format!("/cards/{key}"), &[])?;
        let lists = named_ids(&card["list"]["board"]["lists"]);
        let list = pick_by_name(&lists, status, "list on the card's board")?;
        self.http.send("PATCH", &format!("/cards/{key}"), Some(&json!({ "listPublicId": list })))?;
        Ok(())
    }

    fn create(&self, issue: &NewIssue<'_>) -> Result<String> {
        if let Some(kind) = issue.issue_type {
            bail!("Kan cards have no issue type (got --type {kind}); use --label instead");
        }
        let board = self.board()?;
        let list = pick_by_name(&board.lists, issue.status.unwrap_or(&self.config.default_list), "list on the board")?;
        let labels = issue
            .labels
            .iter()
            .map(|label| pick_by_name(&board.labels, label, "label on the board").cloned())
            .collect::<Result<Vec<String>>>()?;
        let body = new_card_body(issue, list, &labels);
        let created = self.http.send("POST", "/cards", Some(&body))?;
        created["publicId"].as_str().map(ToOwned::to_owned).context("Kan didn't return the new card's public id")
    }
}

/// The `POST /cards` body: the card at the end of `list`, with those label ids and no members.
pub fn new_card_body(issue: &NewIssue<'_>, list: &str, labels: &[String]) -> Value {
    json!({
        "title": issue.summary,
        "description": issue.body,
        "listPublicId": list,
        "labelPublicIds": labels,
        "memberPublicIds": [],
        "position": "end",
    })
}

/// The card from `GET /cards/{id}`, with the comments found in `GET /cards/{id}/activities`
/// (fetched newest first). An edited comment can appear in more than one activity; each counts once.
pub fn card_view(card: &Value, activities: &Value) -> IssueView {
    let mut seen = HashSet::new();
    let mut comments: Vec<IssueComment> = activities["results"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter(|activity| activity["comment"].is_object())
        .filter(|activity| seen.insert(activity["comment"]["publicId"].as_str().unwrap_or_default().to_owned()))
        .map(|activity| IssueComment {
            author: activity["user"]["name"].as_str().unwrap_or("someone").to_owned(),
            date: date_of(activity["createdAt"].as_str()),
            body: text(&activity["comment"]["comment"]),
        })
        .collect();
    comments.reverse();
    IssueView {
        key: text(&card["publicId"]),
        title: text(&card["title"]),
        kind: None,
        status: text(&card["list"]["name"]),
        labels: names(&card["labels"]),
        description: text(&card["description"]),
        url: None,
        comments,
    }
}

/// The cards from `GET /boards/{id}/cards`.
pub fn card_summaries(cards: &Value) -> Vec<IssueSummary> {
    cards["results"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .map(|card| IssueSummary {
            key: text(&card["publicId"]),
            title: text(&card["title"]),
            status: text(&card["list"]["name"]),
            labels: names(&card["labels"]),
        })
        .collect()
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

fn names(items: &Value) -> Vec<String> {
    items.as_array().map(Vec::as_slice).unwrap_or_default().iter().filter_map(|item| item["name"].as_str().map(ToOwned::to_owned)).collect()
}

/// `[{ name, publicId }…]` as `(name, public id)` pairs.
fn named_ids(items: &Value) -> Vec<(String, String)> {
    items
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(|item| Some((item["name"].as_str()?.to_owned(), item["publicId"].as_str()?.to_owned())))
        .collect()
}

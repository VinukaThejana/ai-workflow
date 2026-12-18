//! A Kan board, through Kan's REST API v1 (`<site>/api/v1`, OpenAPI at `/api/v1/openapi.json`).
//! Auth is `Authorization: Bearer $AIWF_KAN_TOKEN`. A card's list is its status. A card's key is
//! its workspace's `cardPrefix` plus its `cardNumber` (`BET-12`) when Kan has both, else its
//! public id (`u53izm228xhr`); commands take either, and resolve `BET-12` on the board.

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
        "- A card's key is its workspace prefix and number, like `BET-12`; its public id (the last part of its URL, `…/cards/<id>`) works too. `list` prints the keys.\n\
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

/// A board's lists and labels, as `(name, public id)`, its workspace's card prefix, and its
/// cards' numbers, as `(cardNumber, public id)`.
struct Board {
    name: String,
    lists: Vec<(String, String)>,
    labels: Vec<(String, String)>,
    prefix: Option<String>,
    numbers: Vec<(u64, String)>,
}

impl KanClient {
    /// A client for `api` (e.g. `https://kan.example.com/api/v1`), authenticated with `token`.
    pub fn new(api: &str, token: &str, config: Kan) -> Self {
        Self { http: Http::new("Kan", api, vec![("Authorization", format!("Bearer {token}"))]), config }
    }

    fn board(&self) -> Result<Board> {
        let board = self.http.get(&format!("/boards/{}", self.config.board), &[])?;
        let numbers = board["lists"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .flat_map(|list| list["cards"].as_array().map(Vec::as_slice).unwrap_or_default())
            .filter_map(|card| Some((card["cardNumber"].as_u64()?, card["publicId"].as_str()?.to_owned())))
            .collect();
        Ok(Board {
            name: text(&board["name"]),
            lists: named_ids(&board["lists"]),
            labels: named_ids(&board["labels"]),
            prefix: card_prefix(&board["workspace"]),
            numbers,
        })
    }

    /// The public id `key` names: a public id as is, or `BET-12` (any case) looked up among the
    /// board's cards by its workspace prefix and card number. Only ids reach a URL.
    pub fn resolve(&self, key: &str) -> Result<String> {
        let Some((prefix, number)) = numbered_key(key) else {
            if KeyStyle::KanCard.is_issue_key(key) {
                return Ok(key.to_owned());
            }
            bail!("'{key}' isn't a Kan key: expected {}", KeyStyle::KanCard.describe());
        };
        let board = self.board()?;
        match &board.prefix {
            Some(own) if own.eq_ignore_ascii_case(prefix) => {}
            Some(own) => bail!("'{key}' isn't on board '{}': its cards are numbered {own}-n", board.name),
            None => bail!("Kan didn't say board '{}''s card prefix, so '{key}' can't be looked up; use the card's public id", board.name),
        }
        board
            .numbers
            .iter()
            .find(|(n, _)| *n == number)
            .map(|(_, id)| id.clone())
            .ok_or_else(|| anyhow!("no card {key} on board '{}'", board.name))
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
        let id = self.resolve(key)?;
        let card = self.http.get(&format!("/cards/{id}"), &[])?;
        let activities = self.http.get(&format!("/cards/{id}/activities"), &[("limit", "100"), ("order", "newest")])?;
        Ok(card_view(&card, &activities))
    }

    fn list(&self, status: Option<&str>) -> Result<Vec<IssueSummary>> {
        // The board names the workspace's card prefix, which the card list leaves out.
        let board = self.board()?;
        let list_id = match status {
            Some(name) => Some(pick_by_name(&board.lists, name, "list on the board")?.clone()),
            None => None,
        };
        let mut query = vec![("limit", "500")];
        if let Some(id) = &list_id {
            query.push(("listPublicIds", id));
        }
        let cards = self.http.get(&format!("/boards/{}/cards", self.config.board), &query)?;
        Ok(card_summaries(&cards, board.prefix.as_deref()))
    }

    fn comment(&self, key: &str, markdown: &str) -> Result<()> {
        let id = self.resolve(key)?;
        self.http.send("POST", &format!("/cards/{id}/comments"), Some(&json!({ "comment": markdown })))?;
        Ok(())
    }

    fn transition(&self, key: &str, status: &str) -> Result<()> {
        let id = self.resolve(key)?;
        // A card carries its board's lists, so its own board decides, wherever it lives.
        let card = self.http.get(&format!("/cards/{id}"), &[])?;
        let lists = named_ids(&card["list"]["board"]["lists"]);
        let list = pick_by_name(&lists, status, "list on the card's board")?;
        self.http.send("PATCH", &format!("/cards/{id}"), Some(&json!({ "listPublicId": list })))?;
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
        created["publicId"].as_str().context("Kan didn't return the new card's public id")?;
        let prefix = card_prefix(&created["list"]["board"]["workspace"]).or(board.prefix);
        Ok(card_key(&created, prefix.as_deref()))
    }
}

/// `(prefix, number)` of a `<PREFIX>-<NUMBER>` key in any case, e.g. `bet-12` → `("bet", 12)`.
fn numbered_key(key: &str) -> Option<(&str, u64)> {
    if !KeyStyle::KanCard.is_issue_key(key) {
        return None;
    }
    let (prefix, number) = key.rsplit_once('-')?;
    Some((prefix, number.parse().ok()?))
}

/// A workspace's `cardPrefix`, if Kan sent a non-empty one.
pub(crate) fn card_prefix(workspace: &Value) -> Option<String> {
    workspace["cardPrefix"].as_str().filter(|prefix| !prefix.is_empty()).map(str::to_uppercase)
}

/// A card's key: `<prefix>-<cardNumber>` when both are known, else its public id.
pub fn card_key(card: &Value, prefix: Option<&str>) -> String {
    match (prefix, card["cardNumber"].as_u64()) {
        (Some(prefix), Some(number)) => format!("{prefix}-{number}"),
        _ => text(&card["publicId"]),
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
    let key = card_key(card, card_prefix(&card["list"]["board"]["workspace"]).as_deref());
    let id = text(&card["publicId"]);
    IssueView {
        id: (key != id).then_some(id),
        key,
        title: text(&card["title"]),
        kind: None,
        status: text(&card["list"]["name"]),
        labels: names(&card["labels"]),
        description: text(&card["description"]),
        url: None,
        comments,
    }
}

/// The cards from `GET /boards/{id}/cards`, keyed `<prefix>-<cardNumber>` when the board's
/// workspace `prefix` is known.
pub fn card_summaries(cards: &Value, prefix: Option<&str>) -> Vec<IssueSummary> {
    cards["results"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .map(|card| IssueSummary {
            key: card_key(card, prefix),
            title: text(&card["title"]),
            status: text(&card["list"]["name"]),
            labels: names(&card["labels"]),
        })
        .collect()
}

pub(crate) fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

fn names(items: &Value) -> Vec<String> {
    items.as_array().map(Vec::as_slice).unwrap_or_default().iter().filter_map(|item| item["name"].as_str().map(ToOwned::to_owned)).collect()
}

/// `[{ name, publicId }…]` as `(name, public id)` pairs.
pub(crate) fn named_ids(items: &Value) -> Vec<(String, String)> {
    items
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(|item| Some((item["name"].as_str()?.to_owned(), item["publicId"].as_str()?.to_owned())))
        .collect()
}

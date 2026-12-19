//! `docs.store: kan`: a project's documents as cards on a Kan board, one card per file, through
//! Kan's REST API v1 with `$AIWF_KAN_TOKEN`. Each kind of document has its own list
//! (`docs.lists`); ticket cards are sub-issues of their spec's card. A card's description is the
//! file's markdown plus a hidden `<!-- aiwf:path=… -->` marker naming the file.
//!
//! A card is approved when it carries `docs.approvedLabel`, applied by someone other than the
//! account aiwf runs as (the agent holds that account's token), unless
//! `docs.allowSelfApproval` is on. aiwf only ever adds `docs.draftLabel` and removes the approval.

use super::{CREATE_LIMIT, DocsBackend, NewDoc, RemoteDoc, Revision, Saved};
use super::local::Collection;
use crate::schema::{KanDocs, Site, Tracker, WorkflowConfig};
use crate::tracker::http::{Http, status_of};
use crate::tracker::kan::{TOKEN_ENV, card_key, card_prefix, named_ids, text};
use crate::tracker::{host_of, https_base, pick_by_name};
use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Value, json};
use std::cell::OnceCell;

/// Names the state file: `.aiwf/kan-docs-state.json`.
pub const STORE_ID: &str = "kan";

/// How many cards are read at once.
const PARALLEL_READS: usize = 8;

/// The Kan instance holding the docs: `docs.site`, else the Kan tracker's site.
pub fn site(config: &WorkflowConfig) -> Option<&Site> {
    let docs = config.docs.kan()?;
    docs.site.as_ref().or(match &config.tracker {
        Some(Tracker::Kan(kan)) => Some(&kan.site),
        _ => None,
    })
}

/// The docs host the workspace sandbox must reach, for `store: kan`.
pub fn host(config: &WorkflowConfig) -> Option<String> {
    site(config).map(|site| host_of(site))
}

/// A client for the project's docs board, acting as the owner of `$AIWF_KAN_TOKEN`.
pub fn connect(config: &WorkflowConfig) -> Result<KanDocsClient> {
    let docs = config.docs.kan().context("this project's docs aren't in Kan (docs.store isn't kan)")?;
    let site = site(config).context("docs.site is required with `store: kan` unless the tracker is Kan")?;
    let token = std::env::var(TOKEN_ENV).map_err(|_| anyhow!("no Kan API key: set ${TOKEN_ENV} (create one in Kan's settings → API keys)"))?;
    Ok(KanDocsClient::new(&format!("{}/api/v1", https_base(site)), &token, docs.clone()))
}

/// An authenticated client for the docs board. Reads the board once per run.
pub struct KanDocsClient {
    http: Http,
    /// The Kan host, for messages.
    host: String,
    config: KanDocs,
    board: OnceCell<Board>,
    me: OnceCell<(String, String)>,
}

/// The docs board: its lists and labels as `(name, public id)`, its cards as `(public id, list
/// id)`, and its workspace's card prefix.
struct Board {
    name: String,
    prefix: Option<String>,
    lists: Vec<(String, String)>,
    labels: Vec<(String, String)>,
    cards: Vec<(String, String)>,
}

impl KanDocsClient {
    /// A client for `api` (e.g. `https://kan.example.com/api/v1`), authenticated with `token`.
    pub fn new(api: &str, token: &str, config: KanDocs) -> Self {
        let http = Http::new("Kan", api, vec![("Authorization", format!("Bearer {token}"))]);
        Self { http, host: host_of(api), config, board: OnceCell::new(), me: OnceCell::new() }
    }

    fn board(&self) -> Result<&Board> {
        if let Some(board) = self.board.get() {
            return Ok(board);
        }
        let value = self.http.get(&format!("/boards/{}", self.config.board), &[])?;
        let cards = value["lists"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .flat_map(|list| {
                let list_id = text(&list["publicId"]);
                list["cards"].as_array().map(Vec::as_slice).unwrap_or_default().iter().map(move |card| (text(&card["publicId"]), list_id.clone()))
            })
            .filter(|(id, _)| !id.is_empty())
            .collect();
        let board = Board {
            name: text(&value["name"]),
            prefix: card_prefix(&value["workspace"]),
            lists: named_ids(&value["lists"]),
            labels: named_ids(&value["labels"]),
            cards,
        };
        Ok(self.board.get_or_init(|| board))
    }

    /// `(id, name)` of the account the token belongs to.
    fn me(&self) -> Result<&(String, String)> {
        if let Some(me) = self.me.get() {
            return Ok(me);
        }
        let me = self.http.get("/users/me", &[])?;
        let name = me["name"].as_str().filter(|name| !name.is_empty()).or_else(|| me["email"].as_str()).unwrap_or("unknown").to_owned();
        Ok(self.me.get_or_init(|| (text(&me["id"]), name)))
    }

    /// The list name each collection goes in.
    fn list_name(&self, collection: Collection) -> &str {
        let lists = &self.config.lists;
        match collection {
            Collection::Architecture => &lists.architecture,
            Collection::Prds => &lists.prds,
            Collection::Specs => &lists.specs,
            Collection::Tickets => lists.tickets.as_deref().unwrap_or(&lists.specs),
        }
    }

    fn label_id(&self, name: &str, field: &str) -> Result<String> {
        pick_by_name(&self.board()?.labels, name, &format!("label on the docs board for docs.{field}")).cloned()
    }

    fn remote_doc(&self, card: &Value) -> RemoteDoc {
        let prefix = card_prefix(&card["list"]["board"]["workspace"]).or_else(|| self.board.get().and_then(|board| board.prefix.clone()));
        let approved = card["labels"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .any(|label| label["name"].as_str().is_some_and(|name| name.eq_ignore_ascii_case(&self.config.approved_label)));
        RemoteDoc { id: text(&card["publicId"]), key: card_key(card, prefix.as_deref()), title: text(&card["title"]), body: text(&card["description"]), approved, revision: None }
    }

    /// Confirms the token, the board, every configured list and both labels. Names every missing
    /// list and label at once, with the fix.
    pub fn doctor(&self) -> Result<String> {
        let (_, who) = self.me()?.clone();
        let board = self.board()?;
        let has = |names: &[(String, String)], wanted: &str| names.iter().any(|(name, _)| name.eq_ignore_ascii_case(wanted));
        let lists = &self.config.lists;
        let mut wanted_lists = vec![("lists.architecture", &*lists.architecture), ("lists.prds", &*lists.prds), ("lists.specs", &*lists.specs)];
        if let Some(tickets) = &lists.tickets {
            wanted_lists.push(("lists.tickets", tickets));
        }
        let mut wanted_labels = vec![("approvedLabel", &*self.config.approved_label)];
        if let Some(draft) = &self.config.draft_label {
            wanted_labels.push(("draftLabel", draft));
        }
        let missing_lists: Vec<String> = wanted_lists.iter().filter(|(_, name)| !has(&board.lists, name)).map(|(field, name)| format!("list '{name}' (docs.{field})")).collect();
        let missing_labels: Vec<String> = wanted_labels.iter().filter(|(_, name)| !has(&board.labels, name)).map(|(field, name)| format!("label '{name}' (docs.{field})")).collect();
        if !missing_lists.is_empty() || !missing_labels.is_empty() {
            let missing: Vec<String> = missing_lists.into_iter().chain(missing_labels).collect();
            let names = |items: &[(String, String)]| items.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>().join(", ");
            bail!(
                "docs board '{}' has no {}. Create them on the board in Kan, or change aiwf.yaml's docs: block to names it has (lists: {}; labels: {})",
                board.name,
                missing.join(", "),
                if board.lists.is_empty() { "none".to_owned() } else { names(&board.lists) },
                if board.labels.is_empty() { "none".to_owned() } else { names(&board.labels) },
            );
        }
        let self_approval = if self.config.allow_self_approval { "; self-approval allowed" } else { "" };
        Ok(format!(
            "docs board '{}' on {} as {who}: lists and labels found, approval is the '{}' label{self_approval}",
            board.name,
            self.host,
            self.config.approved_label
        ))
    }
}

impl DocsBackend for KanDocsClient {
    fn id(&self) -> &'static str {
        STORE_ID
    }

    fn name(&self) -> &'static str {
        "Kan"
    }

    fn approval_name(&self) -> &str {
        &self.config.approved_label
    }

    fn doctor(&self) -> Result<String> {
        Self::doctor(self)
    }

    fn list(&self) -> Result<Vec<RemoteDoc>> {
        let board = self.board()?;
        let collections = [Collection::Architecture, Collection::Prds, Collection::Specs, Collection::Tickets];
        let list_ids = collections
            .iter()
            .map(|collection| pick_by_name(&board.lists, self.list_name(*collection), "list on the docs board").cloned())
            .collect::<Result<Vec<String>>>()?;
        let ids: Vec<&str> = board.cards.iter().filter(|(_, list)| list_ids.contains(list)).map(|(id, _)| id.as_str()).collect();
        let http = &self.http;
        let cards: Vec<Result<Value>> = std::thread::scope(|scope| {
            ids.chunks(PARALLEL_READS)
                .flat_map(|chunk| {
                    let handles: Vec<_> = chunk.iter().map(|id| scope.spawn(move || http.get(&format!("/cards/{id}"), &[]))).collect();
                    handles.into_iter().map(|handle| handle.join().expect("card read thread panicked")).collect::<Vec<_>>()
                })
                .collect()
        });
        cards.into_iter().map(|card| card.map(|card| self.remote_doc(&card))).collect()
    }

    fn fetch(&self, id: &str) -> Result<Option<RemoteDoc>> {
        match self.http.get(&format!("/cards/{id}"), &[]) {
            Ok(card) if card["archivedAt"].is_string() => Ok(None),
            Ok(card) => Ok(Some(self.remote_doc(&card))),
            Err(error) if status_of(&error) == Some(404) => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn create(&self, doc: &NewDoc<'_>) -> Result<Saved> {
        let board = self.board()?;
        let list = pick_by_name(&board.lists, self.list_name(doc.collection), "list on the docs board")?;
        let labels: Vec<String> = self.config.draft_label.as_deref().map(|draft| self.label_id(draft, "draftLabel")).transpose()?.into_iter().collect();
        // POST /cards caps the description; a longer one is patched in right after.
        let long = doc.body.len() > CREATE_LIMIT;
        let description = if long {
            format!("aiwf is uploading `{}`…\n\n<!-- aiwf:path={} -->\n", doc.path, doc.path)
        } else {
            doc.body.to_owned()
        };
        let mut body = json!({
            "title": doc.title,
            "description": description,
            "listPublicId": list,
            "labelPublicIds": labels,
            "memberPublicIds": [],
            "position": "end",
        });
        if let Some(parent) = doc.parent {
            body["parentCardPublicId"] = json!(parent);
        }
        let created = self.http.send("POST", "/cards", Some(&body))?;
        let id = created["publicId"].as_str().context("Kan didn't return the new card's public id")?.to_owned();
        if long {
            self.http.send("PATCH", &format!("/cards/{id}"), Some(&json!({ "description": doc.body })))?;
        }
        Ok(Saved { id, revision: None })
    }

    fn update(&self, id: &str, _base_version: Option<u64>, title: &str, body: &str) -> Result<Option<Revision>> {
        self.http.send("PATCH", &format!("/cards/{id}"), Some(&json!({ "title": title, "description": body })))?;
        Ok(None)
    }

    fn mark_draft(&self, doc: &RemoteDoc) -> Result<()> {
        if doc.approved {
            let approved = self.label_id(&self.config.approved_label, "approvedLabel")?;
            self.http.send("DELETE", &format!("/cards/{}/labels/{approved}", doc.id), None)?;
        }
        if let Some(draft) = &self.config.draft_label {
            let draft = self.label_id(draft, "draftLabel")?;
            self.http.send("PUT", &format!("/cards/{}/labels/{draft}", doc.id), None)?;
        }
        Ok(())
    }

    fn comment(&self, id: &str, markdown: &str) -> Result<()> {
        self.http.send("POST", &format!("/cards/{id}/comments"), Some(&json!({ "comment": markdown })))?;
        Ok(())
    }

    /// The newest activity adding `approvedLabel` names who applied it. Applied with the token's
    /// own account, it doesn't count unless `allowSelfApproval`.
    fn approval_problem(&self, doc: &RemoteDoc) -> Result<Option<String>> {
        if self.config.allow_self_approval {
            return Ok(None);
        }
        let (me, name) = self.me()?;
        let activities = self.http.get(&format!("/cards/{}/activities", doc.id), &[("limit", "100"), ("order", "newest")])?;
        let applied_by = activities["results"].as_array().map(Vec::as_slice).unwrap_or_default().iter().find_map(|activity| {
            let kind = activity["type"].as_str().unwrap_or_default();
            let label = activity["label"]["name"].as_str()?;
            (kind.contains("label") && !kind.contains("remove") && label.eq_ignore_ascii_case(&self.config.approved_label))
                .then(|| activity["user"]["id"].as_str().unwrap_or_default().to_owned())
        });
        Ok(applied_by.filter(|user| user == me).map(|_| {
            format!(
                "'{}' was applied with your own Kan account ({name}), which aiwf and the agent use; someone else must approve (or set docs.allowSelfApproval: true)",
                self.config.approved_label
            )
        }))
    }
}

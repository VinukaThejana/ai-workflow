//! `docs.store: kan-documents`: a project's documents as Kan Project Documents on a board, one
//! versioned markdown document per file, through Kan's REST API v1 with `$AIWF_KAN_TOKEN`. A
//! document's body is the file's markdown plus a hidden `<!-- aiwf:path=… -->` marker naming the
//! file; its slug ([`slug_for`]) and title are derived from the path, but only the marker and the
//! document's public id identify it.
//!
//! Every save makes a new Kan version. Publishing sends the version last pulled as `baseVersion`,
//! so Kan itself refuses an update over a save made since (with `--force`, the version just read).
//!
//! There are no labels: a PRD or spec is approved when its body says `status: approved` and every
//! revision from the one that set it to the current one was saved by someone other than the
//! account aiwf runs as (the agent holds that account's token), unless `docs.allowSelfApproval`.
//! Kan names a revision's saver only by display name, so that's compared with the token owner's
//! name and email, and a saver Kan can't name (a deleted account, no display name) never approves.
//! aiwf only ever writes `status: draft`.

use super::{DocsBackend, NewDoc, RemoteDoc, Revision, Saved, Stale, header_field, status_of};
use crate::schema::{KanDocuments, Site, Tracker, WorkflowConfig};
use crate::tracker::KeyStyle;
use crate::tracker::http::{Http, status_of as http_status};
use crate::tracker::kan::{KanClient, TOKEN_ENV, text};
use crate::tracker::{host_of, https_base};
use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::cell::OnceCell;

/// Names the state file: `.aiwf/kan-documents-docs-state.json`.
pub const STORE_ID: &str = "kan-documents";

/// How many documents are read at once.
const PARALLEL_READS: usize = 8;

/// Kan's longest slug (`CreateDocumentDto.slug`: `maxLength: 100`).
const SLUG_MAX: usize = 100;

/// The Kan instance holding the documents: `docs.site`, else the Kan tracker's site.
pub fn site(config: &WorkflowConfig) -> Option<&Site> {
    let docs = config.docs.kan_documents()?;
    docs.site.as_ref().or(match &config.tracker {
        Some(Tracker::Kan(kan)) => Some(&kan.site),
        _ => None,
    })
}

/// The docs host the workspace sandbox must reach, for `store: kan-documents`.
pub fn host(config: &WorkflowConfig) -> Option<String> {
    site(config).map(|site| host_of(site))
}

/// A client for the project's documents, acting as the owner of `$AIWF_KAN_TOKEN`. When the
/// tracker is Kan on the same instance, published specs and tickets are linked to their cards.
pub fn connect(config: &WorkflowConfig) -> Result<KanDocumentsClient> {
    let docs = config.docs.kan_documents().context("this project's docs aren't Kan documents (docs.store isn't kan-documents)")?;
    let site = site(config).context("docs.site is required with `store: kan-documents` unless the tracker is Kan")?;
    let token = std::env::var(TOKEN_ENV).map_err(|_| anyhow!("no Kan API key: set ${TOKEN_ENV} (create one in Kan's settings → API keys)"))?;
    let client = KanDocumentsClient::new(&format!("{}/api/v1", https_base(site)), &token, docs.clone());
    Ok(match &config.tracker {
        Some(Tracker::Kan(kan)) if kan.enabled && host_of(&kan.site) == host_of(site) => {
            client.with_cards(KanClient::new(&format!("{}/api/v1", https_base(&kan.site)), &token, kan.clone()))
        }
        _ => client,
    })
}

/// The slug of the document holding `path`: readable for the standard layout (`architecture`,
/// `architecture-<name>`, `prd-<area>`, `spec-<folder>`, `ticket-<folder>-<file>`), lowercased,
/// and always valid for Kan (`^[a-z0-9]+(?:-[a-z0-9]+)*$`, at most 100 characters). Any other
/// path (e.g. an evidence note under `prds/<area>/inputs/`), a name with characters the readable
/// form would drop, or a slug too long gets the first 8 hex characters of the path's SHA-256
/// appended, so different paths don't share a slug.
pub fn slug_for(path: &str) -> String {
    let parts: Vec<&str> = path.trim_end_matches(".md").split('/').collect();
    let readable: Option<Vec<&str>> = match parts.as_slice() {
        ["ARCHITECTURE"] => Some(vec!["architecture"]),
        ["architecture", name] => Some(vec!["architecture", name]),
        ["prds", area, "prd"] => Some(vec!["prd", area]),
        ["specs", folder, "spec"] => Some(vec!["spec", folder]),
        ["specs", folder, "tickets", file] => Some(vec!["ticket", folder, file]),
        _ => None,
    };
    let plain = |part: &&str| !part.is_empty() && part.split('-').all(|word| !word.is_empty() && word.chars().all(|c| c.is_ascii_alphanumeric()));
    if let Some(readable) = readable.filter(|parts| parts.iter().all(plain)) {
        let slug = readable.join("-").to_ascii_lowercase();
        if slug.len() <= SLUG_MAX {
            return slug;
        }
    }
    let digest = Sha256::digest(path.as_bytes());
    let hash: String = digest.iter().take(4).map(|byte| format!("{byte:02x}")).collect();
    let words: Vec<String> = parts
        .join("-")
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    let mut stem = words.join("-");
    stem.truncate(SLUG_MAX - hash.len() - 1);
    let stem = stem.trim_end_matches('-');
    if stem.is_empty() { hash } else { format!("{stem}-{hash}") }
}

/// An authenticated client for the docs board's Project Documents.
pub struct KanDocumentsClient {
    http: Http,
    /// The Kan host, for messages.
    host: String,
    config: KanDocuments,
    /// The Kan tracker's board, to link published specs and tickets to their cards.
    cards: Option<KanClient>,
    me: OnceCell<Me>,
}

/// The account the token belongs to, as revisions may name it.
struct Me {
    /// Its display name and email, trimmed and non-empty: a revision saved by either is its own.
    names: Vec<String>,
    /// How messages name it.
    shown: String,
}

impl KanDocumentsClient {
    /// A client for `api` (e.g. `https://kan.example.com/api/v1`), authenticated with `token`.
    pub fn new(api: &str, token: &str, config: KanDocuments) -> Self {
        let http = Http::new("Kan", api, vec![("Authorization", format!("Bearer {token}"))]);
        Self { http, host: host_of(api), config, cards: None, me: OnceCell::new() }
    }

    /// The same client, linking published specs and tickets to their cards on `tracker`'s board.
    pub fn with_cards(self, tracker: KanClient) -> Self {
        Self { cards: Some(tracker), ..self }
    }

    fn me(&self) -> Result<&Me> {
        if let Some(me) = self.me.get() {
            return Ok(me);
        }
        let user = self.http.get("/users/me", &[])?;
        let names: Vec<String> =
            [&user["name"], &user["email"]].iter().filter_map(|value| value.as_str()).map(str::trim).filter(|name| !name.is_empty()).map(ToOwned::to_owned).collect();
        let shown = names.first().cloned().unwrap_or_else(|| "unknown".to_owned());
        Ok(self.me.get_or_init(|| Me { names, shown }))
    }

    fn documents_path(&self) -> String {
        format!("/projects/{}/documents", self.config.board)
    }

    /// Why revision `version`, saved by `saver` (a revision's `createdBy`), can't approve, if it
    /// can't: it's the token owner's, or Kan can't say whose it is.
    fn saver_problem(&self, saver: &Value, version: u64) -> Result<Option<String>> {
        let me = self.me()?;
        let Some(saver) = saver.as_object() else {
            return Ok(Some(format!("version {version} was saved by a deleted Kan account, so aiwf can't tell it wasn't yours; a reviewer must save the approval again")));
        };
        let name = saver.get("name").and_then(Value::as_str).map(str::trim).unwrap_or_default();
        if name.is_empty() {
            return Ok(Some(format!(
                "version {version} was saved by a Kan account with no display name, so aiwf can't tell it wasn't yours; the reviewer must set a name in Kan and save the approval again"
            )));
        }
        Ok(me.names.iter().any(|own| own.eq_ignore_ascii_case(name)).then(|| {
            format!(
                "version {version} was saved with your own Kan account ({}), which aiwf and the agent use; someone else must save `status: approved` (or set docs.allowSelfApproval: true)",
                me.shown
            )
        }))
    }

    /// Confirms the token, the board, and that the instance serves Project Documents.
    pub fn doctor(&self) -> Result<String> {
        let who = self.me()?.shown.clone();
        let board = self.http.get(&format!("/boards/{}", self.config.board), &[])?;
        let name = text(&board["name"]);
        let listed = match self.http.get(&self.documents_path(), &[]) {
            Err(error) if http_status(&error) == Some(404) => bail!(
                "{} answered 404 for board '{name}''s documents: this Kan instance doesn't serve Project Documents. Upgrade it, or use `store: kan` (one card per file)",
                self.host
            ),
            result => result?,
        };
        let count = listed["results"].as_array().map_or(0, Vec::len);
        let self_approval = if self.config.allow_self_approval { "; self-approval allowed" } else { "" };
        Ok(format!(
            "project documents on board '{name}' on {} as {who}: {count} document(s); approval is `status: approved` saved by someone else{self_approval}",
            self.host
        ))
    }
}

/// A document as the engine reads it. "Approved" is its `status:`; who saved it is checked by
/// [`DocsBackend::approval_problem`].
fn remote_doc(document: &Value) -> RemoteDoc {
    let body = text(&document["body"]);
    let approved = status_of(&body) == Some("approved");
    RemoteDoc { id: text(&document["publicId"]), key: text(&document["slug"]), title: text(&document["title"]), body, approved, revision: revision_of(document) }
}

/// A document's (or revision's) `version` and `contentHash`.
fn revision_of(document: &Value) -> Option<Revision> {
    Some(Revision { version: document["version"].as_u64()?, content_hash: text(&document["contentHash"]) })
}

impl DocsBackend for KanDocumentsClient {
    fn id(&self) -> &'static str {
        STORE_ID
    }

    fn name(&self) -> &'static str {
        "Kan"
    }

    fn approval_name(&self) -> &str {
        "status: approved"
    }

    fn doctor(&self) -> Result<String> {
        Self::doctor(self)
    }

    /// The board's documents, each read in full (the list leaves bodies out).
    fn list(&self) -> Result<Vec<RemoteDoc>> {
        let listed = self.http.get(&self.documents_path(), &[])?;
        let ids: Vec<String> = listed["results"].as_array().map(Vec::as_slice).unwrap_or_default().iter().map(|doc| text(&doc["publicId"])).filter(|id| !id.is_empty()).collect();
        let http = &self.http;
        let documents: Vec<Result<Value>> = std::thread::scope(|scope| {
            ids.chunks(PARALLEL_READS)
                .flat_map(|chunk| {
                    let handles: Vec<_> = chunk.iter().map(|id| scope.spawn(move || http.get(&format!("/documents/{id}"), &[]))).collect();
                    handles.into_iter().map(|handle| handle.join().expect("document read thread panicked")).collect::<Vec<_>>()
                })
                .collect()
        });
        documents.into_iter().map(|document| document.map(|document| remote_doc(&document))).collect()
    }

    fn fetch(&self, id: &str) -> Result<Option<RemoteDoc>> {
        match self.http.get(&format!("/documents/{id}"), &[]) {
            Ok(document) => Ok(Some(remote_doc(&document))),
            Err(error) if http_status(&error) == Some(404) => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// `POST /projects/{board}/documents`. Kan has no size limit on a body, so it goes in whole.
    fn create(&self, doc: &NewDoc<'_>) -> Result<Saved> {
        let slug = slug_for(doc.path);
        let created = match self.http.send("POST", &self.documents_path(), Some(&json!({ "title": doc.title, "slug": slug, "body": doc.body }))) {
            Err(error) if http_status(&error) == Some(409) => {
                return Err(error.context(format!("the slug '{slug}' is taken by another document on the board: rename or delete that one in Kan")));
            }
            result => result?,
        };
        let id = created["publicId"].as_str().context("Kan didn't return the new document's public id")?.to_owned();
        Ok(Saved { id, revision: revision_of(&created) })
    }

    /// `PATCH /documents/{id}` based on `base_version`; Kan's 409 (saved since) is [`Stale`].
    fn update(&self, id: &str, base_version: Option<u64>, title: &str, body: &str) -> Result<Option<Revision>> {
        let base = base_version.context("a Kan document update needs the version it's based on")?;
        match self.http.send("PATCH", &format!("/documents/{id}"), Some(&json!({ "baseVersion": base, "title": title, "body": body }))) {
            Ok(updated) => Ok(revision_of(&updated)),
            Err(error) if http_status(&error) == Some(409) => Err(error.context(Stale)),
            Err(error) => Err(error),
        }
    }

    /// Nothing to do: the body already went up as `status: draft`, and a document carries no
    /// other approval mark.
    fn mark_draft(&self, _doc: &RemoteDoc) -> Result<()> {
        Ok(())
    }

    /// Nothing to do: Kan documents have no comments, and every save is a revision whose diff
    /// Kan shows.
    fn comment(&self, _id: &str, _markdown: &str) -> Result<()> {
        Ok(())
    }

    /// Walks the revisions from the newest back to the one that set `status: approved`; every
    /// one of them must be saved by someone else. Revisions newer than `doc` (saved since it was
    /// read) don't concern its text and are left to the next pull.
    fn approval_problem(&self, doc: &RemoteDoc) -> Result<Option<String>> {
        if self.config.allow_self_approval {
            return Ok(None);
        }
        let current = doc.revision.as_ref().map(|revision| revision.version).context("Kan didn't return the document's version")?;
        let mut before: Option<u64> = None;
        loop {
            let cursor = before.map(|version| version.to_string());
            let mut query = vec![("limit", "100")];
            if let Some(cursor) = &cursor {
                query.push(("beforeVersion", cursor));
            }
            let page = self.http.get(&format!("/documents/{}/revisions", doc.id), &query)?;
            for revision in page["results"].as_array().map(Vec::as_slice).unwrap_or_default() {
                let version = revision["version"].as_u64().context("Kan returned a revision without a version")?;
                if version > current {
                    continue;
                }
                // The current version's text is the document's; older ones are read.
                let approved = version == current || {
                    let saved = self.http.get(&format!("/documents/{}/revisions/{version}", doc.id), &[("include", "body")])?;
                    status_of(saved["body"].as_str().unwrap_or_default()) == Some("approved")
                };
                if !approved {
                    return Ok(None);
                }
                if let Some(problem) = self.saver_problem(&revision["createdBy"], version)? {
                    return Ok(Some(problem));
                }
            }
            match page["nextBeforeVersion"].as_u64() {
                Some(next) if before.is_some_and(|before| next >= before) => {
                    bail!("Kan's revision pages for {} didn't move back past version {next}", doc.key)
                }
                Some(next) => before = Some(next),
                None => return Ok(None),
            }
        }
    }

    /// Links a published spec (`key:`) or ticket (`issueKey:`) to its card on the Kan tracker's
    /// board. `POST /cards/{card}/documents` is idempotent: an existing link isn't reported.
    fn link(&self, id: &str, path: &str, text: &str) -> Option<String> {
        let cards = self.cards.as_ref()?;
        let parts: Vec<&str> = path.split('/').collect();
        let key = match parts.as_slice() {
            ["specs", _, "spec.md"] => header_field(text, "key"),
            ["specs", _, "tickets", _] => header_field(text, "issueKey").or_else(|| header_field(text, "jiraKey")),
            _ => None,
        }
        .filter(|key| KeyStyle::KanCard.is_issue_key(key))?;
        let linked = cards.resolve(&key).and_then(|card| self.http.send("POST", &format!("/cards/{card}/documents"), Some(&json!({ "documentPublicId": id }))));
        match linked {
            Ok(link) if link["created"].as_bool() == Some(false) => None,
            Ok(_) => Some(format!("linked to card {key}")),
            Err(error) => Some(format!("not linked to card {key}: {error:#}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs_are_readable_for_the_standard_layout_and_always_valid() {
        assert_eq!(slug_for("ARCHITECTURE.md"), "architecture");
        assert_eq!(slug_for("architecture/money-flows.md"), "architecture-money-flows");
        assert_eq!(slug_for("prds/billing/prd.md"), "prd-billing");
        assert_eq!(slug_for("specs/BET-3-boost/spec.md"), "spec-bet-3-boost");
        assert_eq!(slug_for("specs/BET-3-boost/tickets/01-api.md"), "ticket-bet-3-boost-01-api");

        let valid = regex::Regex::new(r"^[a-z0-9]+(?:-[a-z0-9]+)*$").unwrap();
        let long = format!("specs/BET-3-{}/spec.md", "x".repeat(150));
        for path in ["prds/billing/inputs/2026-12-01-BET-3-evidence.md", "architecture/money_flows.md", "architecture/a/b.md", long.as_str(), "prds/a/inputs/__.md"] {
            let slug = slug_for(path);
            assert!(valid.is_match(&slug) && slug.len() <= SLUG_MAX, "{path}: {slug}");
            assert_eq!(slug, slug_for(path), "deterministic");
        }
        // What the readable form would merge stays apart.
        assert_ne!(slug_for("architecture/money_flows.md"), slug_for("architecture/money-flows.md"));
        assert_ne!(slug_for("architecture/a/b.md"), slug_for("architecture/a-b.md"));
        assert!(slug_for("prds/billing/inputs/2026-12-01-BET-3-evidence.md").starts_with("prds-billing-inputs-2026-12-01-bet-3-evidence-"));
    }
}

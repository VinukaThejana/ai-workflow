//! Pluggable docs stores: where a project's PRDs, specs, tickets and architecture map live.
//!
//! - `store: git` (the default): the folder holding `aiwf.yaml` is a git repo, and
//!   [`crate::docs`] runs its fetch, pull, push and PR commands. Approval is merging into
//!   `docs.baseBranch` through a reviewed PR.
//! - A **remote** store (`store: kan`, `kan-documents`, `jira`, `confluence`, `linear` or
//!   `github`) keeps one record per file somewhere else, and the folder
//!   holding `aiwf.yaml` is a plain local working copy. The engine here syncs it, whatever the
//!   backend: [`pull`] writes the records down, [`publish`] sends local changes up. A backend
//!   implements only the record operations of [`DocsBackend`].
//!
//! Sync metadata sits in `<docs>/.aiwf/` (write-locked to the agent by the sandbox and guard):
//! `<store>-docs-state.json` maps each path to its record, with content hashes for conflict
//! detection, the store's own revision when it versions records (Kan documents), and the hash of
//! the text a person approved; `approved/<path>` holds that approved text, and `remote/<path>` the
//! remote side of a conflict to merge.
//!
//! "Approved" in a remote store means a person marked the record approved (on a Kan card, a label
//! applied by someone other than the account aiwf runs as; in a Kan document, `status: approved`
//! saved by someone else), recorded by the last pull. `aiwf validate`
//! fails a document marked `status: approved` whose text isn't exactly the approved text, so
//! editing the frontmatter never approves anything.

pub mod confluence;
pub mod github;
pub mod jira;
pub mod kan;
pub mod kan_documents;
pub mod linear;
pub mod local;

use crate::frontmatter::split;
use crate::hashes::content_hash;
use crate::issues::Issue;
use crate::schema::{DocsConfig, DocsStoreKind, UserConfig, WorkflowConfig};
use anyhow::{Context, Result, bail};
use local::{Collection, collection_of, has_status, is_managed_path, managed_files, read_doc, remove_doc, spec_of_ticket, write_doc};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::LazyLock;

/// Where a remote store's sync metadata lives, inside the docs folder.
pub const META_DIR: &str = ".aiwf";

/// The largest description sent when creating a record. Kan's `POST /cards` caps `description`
/// at 10,000 characters (`PATCH` has no cap), so anything longer is created short, then patched.
pub const CREATE_LIMIT: usize = 9_500;

/// One record in a remote store, as its backend reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteDoc {
    /// The backend's id, used in its URLs (a Kan card's public id).
    pub id: String,
    /// What people call it (`BET-12`), for reports.
    pub key: String,
    pub title: String,
    /// The stored text, with the path marker.
    pub body: String,
    /// Whether it carries the store's approval mark (on a Kan card, `approvedLabel`; in a Kan
    /// document, `status: approved`). Who applied it is checked separately, by
    /// [`DocsBackend::approval_problem`].
    pub approved: bool,
    /// The store's own revision of the record, for stores that version records (Kan documents).
    pub revision: Option<Revision>,
}

/// A record's revision in a store that versions records, as the store reports it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Revision {
    /// Goes up by one on every save; sent back as the base of the next update, so the store
    /// refuses an update over a save made since.
    pub version: u64,
    /// The store's hash of the stored text (Kan: SHA-256 of the body, in hex).
    pub content_hash: String,
}

/// A record [`DocsBackend::create`] wrote: its id, and its revision if the store versions records.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Saved {
    pub id: String,
    pub revision: Option<Revision>,
}

/// A store refused an update because the record was saved since the version it was based on.
/// [`publish`] reports it as a conflict, like a changed text.
#[derive(Debug)]
pub struct Stale;

impl std::fmt::Display for Stale {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the record was saved since the version this update is based on")
    }
}

impl std::error::Error for Stale {}

/// A record [`publish`] creates.
#[derive(Debug, Clone, Copy)]
pub struct NewDoc<'a> {
    pub path: &'a str,
    pub collection: Collection,
    pub title: &'a str,
    /// The full text, with the path marker. Backends with a size limit on create handle it.
    pub body: &'a str,
    /// The record it belongs under: a ticket's spec.
    pub parent: Option<&'a str>,
}

/// A remote docs store's record operations. The engine ([`pull`], [`publish`], [`status`]) does
/// the rest: mapping, hashing, conflicts, approval and the local files.
pub trait DocsBackend {
    /// Short lowercase id; names the state file (`.aiwf/<id>-docs-state.json`).
    fn id(&self) -> &'static str;
    /// Its name in messages, e.g. "Kan".
    fn name(&self) -> &'static str;
    /// The approval mark's name, for messages (in Kan, `approvedLabel`).
    fn approval_name(&self) -> &str;
    /// Every record in the store's lists, with its full text.
    fn list(&self) -> Result<Vec<RemoteDoc>>;
    /// One record, or `None` if it's gone.
    fn fetch(&self, id: &str) -> Result<Option<RemoteDoc>>;
    /// Creates a record and returns its id (and revision). Never marks it approved.
    fn create(&self, doc: &NewDoc<'_>) -> Result<Saved>;
    /// Replaces a record's title and text, and returns its new revision. A store that versions
    /// records refuses with [`Stale`] when it was saved since `base_version`; others ignore it.
    fn update(&self, id: &str, base_version: Option<u64>, title: &str, body: &str) -> Result<Option<Revision>>;
    /// Marks a record as awaiting review: withdraws its approval and adds the draft mark.
    fn mark_draft(&self, doc: &RemoteDoc) -> Result<()>;
    /// Adds a comment, in markdown.
    fn comment(&self, id: &str, markdown: &str) -> Result<()>;
    /// Why an approved record's approval doesn't count, if it doesn't (e.g. applied by the
    /// account aiwf runs as).
    fn approval_problem(&self, doc: &RemoteDoc) -> Result<Option<String>>;
    /// Confirms credentials and remote container (board, project, space, team or repo).
    fn doctor(&self) -> Result<String> {
        Ok(format!("{} docs ready", self.name()))
    }
    /// After a publish, links record `id` (holding `path`, whose text is `text`) to the work item
    /// the text names, where the store can: a Kan document to its tracker card. Returns a note
    /// for the report. Never fails a publish: a link that can't be made is a note too.
    fn link(&self, _id: &str, _path: &str, _text: &str) -> Option<String> {
        None
    }
}

/// The store `aiwf.yaml` declares.
pub fn store(config: &WorkflowConfig) -> DocsStoreKind {
    config.docs.store()
}

/// The API host the workspace sandbox must allow for `config`'s docs store, if it's remote.
pub fn host(config: &WorkflowConfig) -> Option<String> {
    match &config.docs {
        DocsConfig::Git(_) | DocsConfig::Local => None,
        DocsConfig::Kan(_) => kan::host(config),
        DocsConfig::KanDocuments(_) => kan_documents::host(config),
        DocsConfig::Jira(_) => jira::host(config),
        DocsConfig::Confluence(_) => confluence::host(config),
        DocsConfig::Linear(_) => Some("api.linear.app".to_owned()),
        DocsConfig::GitHub(_) => Some("api.github.com".to_owned()),
    }
}

/// Connects to the configured remote docs store (`kan`, `kan-documents`, `jira`, `confluence`,
/// `linear` or `github`).
pub fn connect(config: &WorkflowConfig, user: &UserConfig) -> Result<Box<dyn DocsBackend>> {
    match &config.docs {
        DocsConfig::Kan(_) => Ok(Box::new(kan::connect(config)?)),
        DocsConfig::KanDocuments(_) => Ok(Box::new(kan_documents::connect(config)?)),
        DocsConfig::Jira(_) => Ok(Box::new(jira::connect(config, user)?)),
        DocsConfig::Confluence(_) => Ok(Box::new(confluence::connect(config, user)?)),
        DocsConfig::Linear(_) => Ok(Box::new(linear::connect(config)?)),
        DocsConfig::GitHub(_) => Ok(Box::new(github::connect(config)?)),
        DocsConfig::Git(_) | DocsConfig::Local => bail!("this project doesn't use a remote docs store (docs.store is {})", config.docs.store().id()),
    }
}

/// Why the docs store settings can't work, if they can't. Checked when `aiwf.yaml` is loaded.
pub fn config_problem(config: &WorkflowConfig) -> Option<String> {
    match &config.docs {
        DocsConfig::Git(_) | DocsConfig::Local => None,
        DocsConfig::Kan(_) => kan::site(config).is_none().then(|| {
            "docs.site is required with `store: kan` unless `tracker.kind` is `kan` (then the tracker's site is used)".to_owned()
        }),
        DocsConfig::KanDocuments(_) => kan_documents::site(config).is_none().then(|| {
            "docs.site is required with `store: kan-documents` unless `tracker.kind` is `kan` (then the tracker's site is used)".to_owned()
        }),
        DocsConfig::Jira(_) => {
            if jira::site(config).is_none() {
                Some("docs.site is required with `store: jira` unless the tracker is Jira (then the tracker's site is used)".to_owned())
            } else if jira::project(config).is_none() {
                Some("docs.project is required with `store: jira` unless the tracker is Jira (then the tracker's project is used)".to_owned())
            } else {
                None
            }
        }
        DocsConfig::Confluence(_) => confluence::site(config).is_none().then(|| {
            "docs.site is required with `store: confluence` unless the tracker is Jira (then the Jira site is used)".to_owned()
        }),
        DocsConfig::Linear(_) => linear::team(config).is_none().then(|| {
            "docs.team is required with `store: linear` unless `tracker.kind` is `linear` (then the tracker's team is used)".to_owned()
        }),
        DocsConfig::GitHub(_) => github::repo(config).is_none().then(|| {
            "docs.repo is required with `store: github` unless `tracker.kind` is `github` (then the tracker's repo is used)".to_owned()
        }),
    }
}

// ---------------------------------------------------------------- state

/// `<docs>/.aiwf/<store>-docs-state.json`: what the last pull or publish saw, per path.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct State {
    #[serde(default)]
    pub docs: BTreeMap<String, Entry>,
}

/// One path's sync record.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    /// The record's id (a Kan card's public id).
    pub card: String,
    /// Hash of the record's stored text when last seen. Publishing over a record whose text has
    /// changed since is a conflict.
    pub remote_hash: String,
    /// Hash of the local file as last written or published. A different hash is a local edit.
    pub local_hash: String,
    /// Hash of the approved text, when the record was approved at the last pull.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approved: Option<String>,
    /// The store's revision of the record when last seen, for stores that version records (Kan
    /// documents): its `version` is the base an unforced publish sends.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<Revision>,
}

impl State {
    fn file(store: &str) -> String {
        format!("{META_DIR}/{store}-docs-state.json")
    }

    /// The state in `root`; empty if there is none yet.
    pub fn load(root: &Path, store: &str) -> Result<Self> {
        let path = root.join(Self::file(store));
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(error).with_context(|| format!("can't read {}", path.display())),
        };
        let mut state: Self = serde_json::from_str(&text)
            .with_context(|| format!("{} is unreadable; delete it and run `aiwf docs pull` to rebuild it", path.display()))?;
        state.docs.retain(|path, _| is_managed_path(path));
        Ok(state)
    }

    fn save(&self, root: &Path, store: &str) -> Result<()> {
        let path = root.join(Self::file(store));
        std::fs::create_dir_all(root.join(META_DIR)).with_context(|| format!("can't create {}", root.join(META_DIR).display()))?;
        let temp = root.join(format!("{META_DIR}/.{store}-docs-state.json.tmp"));
        std::fs::write(&temp, format!("{}\n", serde_json::to_string_pretty(self)?)).with_context(|| format!("can't write {}", temp.display()))?;
        std::fs::rename(&temp, &path).with_context(|| format!("can't write {}", path.display()))
    }
}

/// Approval errors for a remote store: every PRD or spec marked `status: approved` must be
/// exactly the text approved at the last pull. Nothing for `store: git` or `store: local`, where
/// approval is in-tree.
pub fn approval_issues(root: &Path, config: &WorkflowConfig, documents: &[(String, String)]) -> Vec<Issue> {
    if !config.docs.is_remote() {
        return Vec::new();
    }
    let store = config.docs.store();
    let how = match config.docs.approved_label() {
        Some(label) => format!("apply the '{label}' label to its {}", store.record_word()),
        None => format!("save its {} in {} with `status: approved`", store.record_word(), store.label()),
    };
    let state = match State::load(root, store.id()) {
        Ok(state) => state,
        Err(error) => return vec![Issue::error(State::file(store.id()), format!("{error:#}"))],
    };
    documents
        .iter()
        .filter(|(file, text)| has_status(file) && status_of(text) == Some("approved"))
        .filter(|(file, text)| state.docs.get(file).and_then(|entry| entry.approved.as_deref()) != Some(content_hash(text).as_str()))
        .map(|(file, _)| {
            Issue::error(
                file,
                format!(
                    "is marked approved, but {} hasn't approved this text: run `aiwf docs publish`, have a reviewer (not you) {how}, then run `aiwf docs pull`",
                    store.label(),
                ),
            )
        })
        .collect()
}

// ---------------------------------------------------------------- reports

/// One line of a pull, publish or status report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub label: &'static str,
    pub path: String,
    pub note: String,
    /// Something a person must act on: a conflict, a refused file, a failed write.
    pub problem: bool,
}

/// What a pull, publish or status did, line by line.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    pub lines: Vec<Line>,
}

impl Report {
    fn add(&mut self, label: &'static str, path: impl Into<String>, note: impl Into<String>) {
        self.lines.push(Line { label, path: path.into(), note: note.into(), problem: false });
    }

    fn problem(&mut self, label: &'static str, path: impl Into<String>, note: impl Into<String>) {
        self.lines.push(Line { label, path: path.into(), note: note.into(), problem: true });
    }

    /// How many lines need a person.
    pub fn problems(&self) -> usize {
        self.lines.iter().filter(|line| line.problem).count()
    }

    /// The report as aligned text, ending with a one-line summary.
    pub fn format(&self, verb: &str) -> String {
        let mut out = String::new();
        for line in &self.lines {
            let note = if line.note.is_empty() { String::new() } else { format!("  {}", line.note) };
            out.push_str(&format!("{:<10} {}{note}\n", line.label, line.path));
        }
        let changed = self.lines.iter().filter(|line| !matches!(line.label, "unchanged" | "unmanaged")).count();
        out.push_str(&format!("\n{verb}: {} document(s), {changed} change(s), {} problem(s)", self.lines.len(), self.problems()));
        out
    }
}

// ---------------------------------------------------------------- markers, status and titles

static MARKER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^[ \t]*<!--[ \t]*aiwf:path=(\S+?)[ \t]*-->[ \t]*(?:\r?\n|\z)").expect("valid pattern"));
static STATUS_LINE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^status:[ \t]*(\S+)[ \t]*$").expect("valid pattern"));

/// The path a record's hidden marker names, if it has exactly one.
pub fn marker_path(body: &str) -> Option<String> {
    let mut found = MARKER.captures_iter(body).map(|captures| captures[1].to_owned());
    let first = found.next()?;
    found.next().is_none().then_some(first)
}

/// The file's text with its path marker at the end: an HTML comment, hidden when Kan renders it.
pub fn with_marker(text: &str, path: &str) -> String {
    format!("{}\n\n<!-- aiwf:path={path} -->\n", strip_marker(text).trim_end())
}

/// The text without its path marker, ending with one newline.
pub fn strip_marker(body: &str) -> String {
    let text = MARKER.replace_all(body, "");
    format!("{}\n", text.trim_end())
}

/// Whether a record's text came back as HTML (edited in a rich-text editor), which aiwf can't
/// turn back into the markdown file.
fn looks_like_html(body: &str) -> bool {
    let start = body.trim_start();
    start.starts_with('<') && !start.starts_with("<!--")
}

/// The `status:` value in a document's YAML header.
pub(crate) fn status_of(text: &str) -> Option<&str> {
    let (header, _) = split(text).ok()?;
    header.lines().find_map(|line| STATUS_LINE.captures(line).map(|captures| captures.get(1).map_or("", |m| m.as_str())))
}

/// `text` with the `status:` line of its YAML header set to `approved` or `draft`. Text without
/// a header or a status line is returned as is.
pub fn set_status(text: &str, approved: bool) -> String {
    let wanted = if approved { "approved" } else { "draft" };
    let mut out = String::with_capacity(text.len());
    let mut in_header = false;
    let mut done = false;
    for (index, line) in text.split_inclusive('\n').enumerate() {
        let bare = line.trim_end_matches(['\n', '\r']);
        if index == 0 && bare.trim_start_matches('\u{feff}').trim_end() == "---" {
            in_header = true;
        } else if in_header && bare.trim_end() == "---" {
            in_header = false;
        } else if in_header && !done && STATUS_LINE.is_match(bare) {
            done = true;
            out.push_str(&format!("status: {wanted}{}", &line[bare.len()..]));
            continue;
        }
        out.push_str(line);
    }
    out
}

/// A top-level field of a document's YAML header, as plain text (quotes trimmed), if set.
pub(crate) fn header_field(text: &str, name: &str) -> Option<String> {
    let (header, _) = split(text).ok()?;
    header.lines().find_map(|line| {
        let value = line.strip_prefix(name)?.strip_prefix(':')?.trim().trim_matches(['"', '\'']);
        (!value.is_empty()).then(|| value.to_owned())
    })
}

/// The record title for a file: readable in Kan, e.g. `PRD · Billing` or `Spec · BET-3 · Boost`.
pub fn record_title(path: &str, text: &str) -> String {
    let header_field = |name: &str| header_field(text, name);
    let heading = || text.lines().find_map(|line| line.strip_prefix("# ").map(|title| title.trim().to_owned()));
    let parts: Vec<&str> = path.split('/').collect();
    let title = match parts.as_slice() {
        ["ARCHITECTURE.md"] => "Architecture".to_owned(),
        ["architecture", .., file] => format!("Architecture · {}", heading().unwrap_or_else(|| file.trim_end_matches(".md").to_owned())),
        ["prds", area, "prd.md"] => format!("PRD · {}", header_field("title").unwrap_or_else(|| (*area).to_owned())),
        ["specs", folder, "spec.md"] => {
            let key = header_field("key").unwrap_or_else(|| (*folder).to_owned());
            format!("Spec · {key} · {}", header_field("title").unwrap_or_else(|| (*folder).to_owned()))
        }
        ["specs", folder, "tickets", file] => {
            let number = file.get(..2).unwrap_or("");
            format!("Ticket · {folder} #{number} · {}", header_field("title").unwrap_or_else(|| file.trim_end_matches(".md").to_owned()))
        }
        _ => path.to_owned(),
    };
    title.chars().take(200).collect()
}

/// Each line of `text` with how often it occurs.
fn line_counts(text: &str) -> BTreeMap<&str, usize> {
    text.lines().fold(BTreeMap::new(), |mut map, line| {
        *map.entry(line).or_default() += 1;
        map
    })
}

/// Lines added and removed between two texts, counting each line as a multiset member.
fn line_changes(before: &str, after: &str) -> (usize, usize) {
    let (old, new) = (line_counts(before), line_counts(after));
    let diff = |a: &BTreeMap<&str, usize>, b: &BTreeMap<&str, usize>| {
        a.iter().map(|(line, n)| n.saturating_sub(b.get(line).copied().unwrap_or(0))).sum::<usize>()
    };
    (diff(&new, &old), diff(&old, &new))
}

// ---------------------------------------------------------------- pull

/// Writes the store's records into the local folder (or, with `dry_run`, only reports what a pull
/// would do). A file edited locally since the last sync is never overwritten: if its record changed
/// too, the remote text is saved to `.aiwf/remote/<path>` to merge, and the conflict is reported.
/// Records the approved text of every record a person approved.
pub fn pull(backend: &dyn DocsBackend, root: &Path, dry_run: bool) -> Result<Report> {
    let mut state = State::load(root, backend.id())?;
    let mut report = Report::default();
    let by_card: BTreeMap<String, String> = state.docs.iter().map(|(path, entry)| (entry.card.clone(), path.clone())).collect();

    // Each managed record's path: its marker, else the path the state last saw it at.
    let mut claims: BTreeMap<String, Vec<RemoteDoc>> = BTreeMap::new();
    for doc in backend.list()? {
        match marker_path(&doc.body).or_else(|| by_card.get(&doc.id).cloned()) {
            None => report.add("unmanaged", doc.key.clone(), format!("'{}' has no aiwf:path marker; left alone", doc.title)),
            Some(path) if !is_managed_path(&path) => report.problem("refused", doc.key.clone(), format!("its aiwf:path marker names '{path}', which isn't a docs path")),
            Some(path) => claims.entry(path).or_default().push(doc),
        }
    }

    for (path, docs) in &claims {
        let result = match docs.as_slice() {
            [doc] => pull_one(backend, root, &mut state, &mut report, path, doc, dry_run),
            _ => {
                let keys: Vec<&str> = docs.iter().map(|doc| doc.key.as_str()).collect();
                report.problem("refused", path.clone(), format!("{} all say they hold this file; archive all but one in {}", keys.join(", "), backend.name()));
                Ok(())
            }
        };
        if let Err(error) = result {
            report.problem("failed", path.clone(), format!("{error:#}"));
        }
    }

    let gone: Vec<String> = state.docs.keys().filter(|path| !claims.contains_key(*path)).cloned().collect();
    for path in gone {
        report.add("gone", path.clone(), format!("its record is no longer in {}; the local file is kept, and publishing recreates it", backend.name()));
        if !dry_run {
            state.docs.remove(&path);
            remove_doc(&root.join(META_DIR).join("approved"), &path)?;
        }
    }
    if !dry_run {
        state.save(root, backend.id())?;
    }
    Ok(report)
}

fn pull_one(backend: &dyn DocsBackend, root: &Path, state: &mut State, report: &mut Report, path: &str, doc: &RemoteDoc, dry_run: bool) -> Result<()> {
    if looks_like_html(&doc.body) {
        report.problem(
            "skipped",
            path,
            format!("{} holds HTML (edited in the rich-text editor?), which aiwf can't turn back into markdown; restore its markdown in {}", doc.key, backend.name()),
        );
        return Ok(());
    }
    let mut approved = doc.approved;
    let mut note = Vec::new();
    if approved && let Some(problem) = backend.approval_problem(doc)? {
        approved = false;
        note.push(format!("approval ignored: {problem}"));
    }
    let remote = if has_status(path) { set_status(&strip_marker(&doc.body), approved) } else { strip_marker(&doc.body) };
    let remote_hash = content_hash(&doc.body);
    let local = read_doc(root, path)?;
    let entry = state.docs.get(path).cloned();

    let local_edited = match (&local, &entry) {
        (Some(text), Some(entry)) => content_hash(text) != entry.local_hash,
        (Some(text), None) => content_hash(text) != content_hash(&remote),
        (None, _) => false,
    };
    let remote_changed = entry.as_ref().is_none_or(|entry| entry.remote_hash != remote_hash || entry.card != doc.id);
    if approved {
        note.push("approved".to_owned());
    }

    let approved_dir = root.join(META_DIR).join("approved");
    let remote_dir = root.join(META_DIR).join("remote");
    let approved_hash = approved.then(|| content_hash(&remote));
    if local_edited && remote_changed {
        report.problem(
            "conflict",
            path,
            format!("edited here and in {} ({}): merge .aiwf/remote/{path} into it, then publish", backend.name(), doc.key),
        );
        if !dry_run {
            write_doc(&remote_dir, path, &remote)?;
            let local_hash = entry.as_ref().map_or_else(String::new, |entry| entry.local_hash.clone());
            state.docs.insert(path.to_owned(), Entry { card: doc.id.clone(), remote_hash, local_hash, approved: approved_hash, revision: doc.revision.clone() });
        }
    } else if local_edited {
        report.add("kept", path, "local edits not published yet");
        if !dry_run && let Some(entry) = state.docs.get_mut(path) {
            entry.approved = approved_hash;
            // The text is unchanged, but the record may have been saved since (e.g. renamed).
            entry.revision = doc.revision.clone();
        }
    } else {
        let label = match &local {
            None => "created",
            Some(text) if text == &remote => "unchanged",
            Some(_) => "updated",
        };
        report.add(label, path, note.join("; "));
        if !dry_run {
            if label != "unchanged" {
                write_doc(root, path, &remote)?;
            }
            remove_doc(&remote_dir, path)?;
            state.docs.insert(
                path.to_owned(),
                Entry { card: doc.id.clone(), remote_hash, local_hash: content_hash(&remote), approved: approved_hash, revision: doc.revision.clone() },
            );
        }
    }
    if !dry_run {
        if approved {
            write_doc(&approved_dir, path, &remote)?;
        } else {
            remove_doc(&approved_dir, path)?;
        }
    }
    Ok(())
}

/// What a pull would change, and which local files would publish, without writing anything.
pub fn status(backend: &dyn DocsBackend, root: &Path) -> Result<Report> {
    let mut report = pull(backend, root, true)?;
    let state = State::load(root, backend.id())?;
    let (files, refused) = managed_files(root);
    for path in files {
        let unpublished = match (read_doc(root, &path), state.docs.get(&path)) {
            (Ok(Some(text)), Some(entry)) => content_hash(&text) != entry.local_hash,
            (Ok(_), None) => true,
            _ => false,
        };
        let reported = report.lines.iter().any(|line| line.path == path && line.label != "unchanged");
        if unpublished && !reported {
            let note = if state.docs.contains_key(&path) { "edited locally" } else { "new: no record yet" };
            report.add("to publish", path, note);
        }
    }
    for path in refused {
        report.problem("refused", path, "a symlink: aiwf only syncs plain files");
    }
    Ok(report)
}

// ---------------------------------------------------------------- publish

/// Sends local changes up: validates first (approval waits on this publish, so only that check
/// is left out), then creates or updates the record of every new or edited file. Refuses to
/// overwrite a record changed since the last pull unless `force`; a store that versions records
/// also gets the version last pulled as the update's base, so it refuses a save made since (with
/// `force`, the version just read). A changed PRD or spec goes up as `status: draft` with its
/// approval withdrawn, so a person approves the new text; nothing here ever approves. Each written
/// record gets a short comment saying what changed (where the store has comments), and is linked
/// to its work item where the store can ([`DocsBackend::link`]).
pub fn publish(backend: &dyn DocsBackend, root: &Path, config: &WorkflowConfig, force: bool) -> Result<Report> {
    let errors: Vec<String> = crate::validate::validate_unapproved(root, config)
        .into_iter()
        .filter(|issue| issue.level == crate::issues::Level::Error)
        .map(|issue| issue.to_string())
        .collect();
    if !errors.is_empty() {
        bail!(
            "aiwf validate found {} error(s); fix them before publishing:\n  {}",
            errors.len(),
            errors.iter().take(10).cloned().collect::<Vec<_>>().join("\n  ")
        );
    }

    let mut state = State::load(root, backend.id())?;
    let mut report = Report::default();
    let (files, refused) = managed_files(root);
    for path in refused {
        report.problem("refused", path, "a symlink: aiwf only publishes plain files");
    }

    // New files need a check that no record already holds them (a teammate's, not pulled yet).
    let new_files: Vec<&String> = files.iter().filter(|path| !state.docs.contains_key(*path)).collect();
    let claimed: BTreeMap<String, String> = if new_files.is_empty() {
        BTreeMap::new()
    } else {
        backend.list()?.into_iter().filter_map(|doc| Some((marker_path(&doc.body)?, doc.key))).collect()
    };

    for path in &files {
        if let Err(error) = publish_one(backend, root, &mut state, &mut report, path, claimed.get(path), force) {
            report.problem("failed", path.clone(), format!("{error:#}"));
        }
        state.save(root, backend.id())?;
    }
    let local: BTreeSet<&String> = files.iter().collect();
    for path in state.docs.keys().filter(|path| !local.contains(path)) {
        report.add("kept", path.clone(), format!("deleted locally; its record stays in {} (archive it there if it's gone for good)", backend.name()));
    }
    Ok(report)
}

fn publish_one(
    backend: &dyn DocsBackend,
    root: &Path,
    state: &mut State,
    report: &mut Report,
    path: &str,
    claimed_by: Option<&String>,
    force: bool,
) -> Result<()> {
    let Some(text) = read_doc(root, path)? else { return Ok(()) };
    let entry = state.docs.get(path).cloned();
    if entry.as_ref().is_some_and(|entry| entry.local_hash == content_hash(&text)) {
        report.add("unchanged", path, "");
        return Ok(());
    }
    let outgoing = if has_status(path) { set_status(&text, false) } else { text.clone() };
    let title = record_title(path, &outgoing);
    let body = with_marker(&outgoing, path);

    let existing = match &entry {
        Some(entry) => backend.fetch(&entry.card)?,
        None => None,
    };
    let conflict = |report: &mut Report, key: &str| {
        report.problem(
            "conflict",
            path,
            format!("{key} changed in {} since your last pull: run `aiwf docs pull` and merge, or publish with --force to overwrite it", backend.name()),
        );
    };
    let (id, revision, label, comment) = match (existing, &entry) {
        (Some(remote), Some(entry)) => {
            if !force && content_hash(&remote.body) != entry.remote_hash {
                conflict(report, &remote.key);
                return Ok(());
            }
            let current = remote.revision.as_ref().map(|revision| revision.version);
            let base = if force { current } else { entry.revision.as_ref().map(|revision| revision.version).or(current) };
            let revision = match backend.update(&remote.id, base, &title, &body) {
                Err(error) if error.is::<Stale>() => {
                    conflict(report, &remote.key);
                    return Ok(());
                }
                result => result?,
            };
            backend.mark_draft(&remote)?;
            let (added, removed) = line_changes(&strip_marker(&remote.body), &outgoing);
            let mut comment = format!("**aiwf** updated this document from `{path}`: +{added} / −{removed} line(s).");
            if remote.approved {
                comment.push_str(&format!(" It changed after approval, so **{}** was removed: please review and approve it again.", backend.approval_name()));
            }
            (remote.id, revision, "updated", comment)
        }
        _ => {
            if let Some(key) = claimed_by {
                report.problem("conflict", path, format!("{key} in {} already holds this file: run `aiwf docs pull` first", backend.name()));
                return Ok(());
            }
            let parent = spec_of_ticket(path).and_then(|spec| state.docs.get(&spec).map(|entry| entry.card.clone()));
            let saved = backend.create(&NewDoc { path, collection: collection_of(path), title: &title, body: &body, parent: parent.as_deref() })?;
            let comment = format!("**aiwf** published this document from `{path}`. It's a draft until a reviewer applies **{}**.", backend.approval_name());
            (saved.id, saved.revision, "created", comment)
        }
    };
    backend.comment(&id, &comment)?;
    let link = backend.link(&id, path, &outgoing);
    if outgoing != text {
        write_doc(root, path, &outgoing)?;
    }
    remove_doc(&root.join(META_DIR).join("approved"), path)?;
    remove_doc(&root.join(META_DIR).join("remote"), path)?;
    state.docs.insert(path.to_owned(), Entry { card: id, remote_hash: content_hash(&body), local_hash: content_hash(&outgoing), approved: None, revision });
    let note = if outgoing != text { "sent as status: draft, awaiting approval" } else { "awaiting approval" };
    report.add(label, path, link.map_or_else(|| note.to_owned(), |link| format!("{note}; {link}")));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markers_round_trip_and_hide_at_the_end() {
        let text = "---\ntitle: x\n---\n# Body\n";
        let body = with_marker(text, "prds/a/prd.md");
        assert_eq!(body, "---\ntitle: x\n---\n# Body\n\n<!-- aiwf:path=prds/a/prd.md -->\n");
        assert_eq!(marker_path(&body).as_deref(), Some("prds/a/prd.md"));
        assert_eq!(strip_marker(&body), text);
        assert_eq!(with_marker(&body, "prds/a/prd.md"), body, "never doubled");
        assert_eq!(marker_path("a\n<!-- aiwf:path=x.md -->\n<!-- aiwf:path=y.md -->"), None, "two markers name nothing");
    }

    #[test]
    fn status_is_set_only_in_the_header() {
        let text = "---\narea: a\nstatus: draft\n---\nstatus: draft in the body\n";
        assert_eq!(set_status(text, true), "---\narea: a\nstatus: approved\n---\nstatus: draft in the body\n");
        assert_eq!(set_status(&set_status(text, true), false), text);
        assert_eq!(set_status("# no header\nstatus: draft\n", true), "# no header\nstatus: draft\n");
        assert_eq!(status_of(text), Some("draft"));
    }

    #[test]
    fn titles_read_well_in_kan() {
        assert_eq!(record_title("prds/billing/prd.md", "---\narea: billing\ntitle: \"Billing\"\nstatus: draft\n---\n"), "PRD · Billing");
        assert_eq!(record_title("specs/BET-3-boost/spec.md", "---\nkey: BET-3\ntitle: Evening boost\n---\n"), "Spec · BET-3 · Evening boost");
        assert_eq!(record_title("specs/BET-3-boost/tickets/02-api.md", "---\ntitle: API\n---\n"), "Ticket · BET-3-boost #02 · API");
        assert_eq!(record_title("architecture/money.md", "# Money flows\n"), "Architecture · Money flows");
        assert_eq!(record_title("ARCHITECTURE.md", ""), "Architecture");
    }

    #[test]
    fn counts_changed_lines() {
        assert_eq!(line_changes("a\nb\nc\n", "a\nc\nd\ne\n"), (2, 1));
    }
}

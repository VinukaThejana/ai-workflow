//! Typed schemas for `aiwf.yaml` and the PRD, spec and ticket headers.
//!
//! Every string with a format (issue keys, commit hashes, requirement ids…) is a newtype that
//! validates on deserialize, and every struct rejects unknown fields, so a typo like
//! `blockedby:` is an error rather than silently ignored.

use crate::deny::DenyPattern;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;
use std::ops::Deref;
use std::sync::LazyLock;

/// Defines a `String` newtype that only deserializes when it matches `$pattern`.
macro_rules! pattern_string {
    ($(#[$doc:meta])* $name:ident, $pattern:literal, $expected:literal) => {
        $(#[$doc])*
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(try_from = "String", into = "String")]
        pub struct $name(String);

        impl TryFrom<String> for $name {
            type Error = String;
            fn try_from(value: String) -> Result<Self, String> {
                static PATTERN: LazyLock<Regex> = LazyLock::new(|| Regex::new($pattern).expect("valid pattern"));
                if PATTERN.is_match(&value) {
                    Ok(Self(value))
                } else {
                    Err(format!("must be {} (was {:?})", $expected, value))
                }
            }
        }

        impl From<$name> for String {
            fn from(value: $name) -> String {
                value.0
            }
        }

        impl Deref for $name {
            type Target = str;
            fn deref(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
}

pattern_string!(
    /// Lowercase kebab-case id, e.g. `rider-earnings` or `acme-api`.
    Slug, r"^[a-z0-9]+(?:-[a-z0-9]+)*$", "a kebab-case id like 'rider-earnings'"
);
pattern_string!(
    /// A repo's folder name in the workspace, e.g. `acme-api` or `acme_mobile_chat`. Unlike a
    /// [`Slug`] it allows underscores, dots and capitals, because it must match the real repo name
    /// (apps import siblings by relative path, like `../acme_mobile_chat`).
    RepoName, r"^[A-Za-z0-9][A-Za-z0-9._-]*$", "a repo name like 'acme-api' or 'acme_mobile_chat'"
);
pattern_string!(
    /// A git branch name, e.g. `main` or `release/2.0`. It can't start with `-`, so it can never
    /// be read by git as an option (a branch named `--upload-pack=<cmd>` would run `<cmd>`).
    BranchName, r"^[A-Za-z0-9_][A-Za-z0-9._/-]*$", "a branch name like 'main' or 'release/2.0'"
);
pattern_string!(
    /// A git remote URL or path. It can't start with `-` or contain whitespace, so git never reads
    /// it as an option.
    RemoteUrl, r"^[^-\s]\S*$", "a git remote like 'git@github.com:org/repo.git'"
);
pattern_string!(
    /// A document's issue key, in any style a supported tracker uses: `PROJ-123` (Jira, Linear,
    /// a Kan card's `<cardPrefix>-<cardNumber>` like `BET-12`, and `DRAFT-n` before a ticket
    /// exists), `GH-123` (GitHub Issues), or a Kan card's public id like `u53izm228xhr`. Which style a project may use is checked against its tracker in
    /// `aiwf validate` ([`crate::tracker::KeyStyle`]).
    IssueKey, r"^(?:[A-Z][A-Z0-9]*-\d+|[a-z0-9]{12})$",
    "an issue key like 'PROJ-123', 'GH-12' or 'DRAFT-1', or a Kan card id like 'u53izm228xhr'"
);
pattern_string!(
    /// Jira project key, e.g. `PROJ`.
    JiraProjectKey, r"^[A-Z][A-Z0-9]*$", "a Jira project key like 'PROJ'"
);
pattern_string!(
    /// Linear team key, e.g. `ENG`: the prefix of that team's issue keys (`ENG-123`).
    TeamKey, r"^[A-Z][A-Z0-9]*$", "a Linear team key like 'ENG'"
);
pattern_string!(
    /// A Kan public id (boards, lists, cards, labels): 12 lowercase letters and digits.
    KanId, r"^[a-z0-9]{12}$", "a Kan public id like 'u53izm228xhr'"
);
pattern_string!(
    /// A host served over HTTPS, optionally written with its `https://` scheme, e.g.
    /// `kan.example.com` or `https://kan.example.com`. No path, so the sandbox can allow exactly
    /// this host.
    Site, r"^(?:https://)?[A-Za-z0-9](?:[A-Za-z0-9.-]*[A-Za-z0-9])?(?::\d+)?/?$",
    "a host like 'kan.example.com' or 'https://kan.example.com'"
);
pattern_string!(
    /// A host the sandbox may reach: exact, or `*.` before a name of at least two parts, so
    /// `*.com` is refused. An optional `:port` limits it to that port.
    Domain, r"^(?:\*\.)?[a-z0-9-]+(?:\.[a-z0-9-]+)+(?::\d{1,5})?$",
    "a host like 'docs.example.com' or '*.example.com'"
);
pattern_string!(
    /// One exact command that runs outside the sandbox. No wildcards, so approving it never
    /// approves another; nothing the shell expands, chains or redirects, and no program path,
    /// since Claude Code keeps those calls sandboxed.
    ExactCommand, r"^[A-Za-z0-9][A-Za-z0-9_.-]*(?: [^\s*?;|&<>$`()\[\]{}\\]+)*$",
    "one exact command like 'gh run list --repo org/name', with no wildcards, pipes or redirects"
);
pattern_string!(
    /// A GitHub repository, `owner/name`.
    GitHubRepo, r"^[A-Za-z0-9-]+/[A-Za-z0-9_.-]+$", "a GitHub repo like 'org/name'"
);
pattern_string!(
    /// Git commit hash, short or full.
    CommitSha, r"^[0-9a-f]{7,40}$", "a git commit hash"
);
pattern_string!(
    /// A short content hash (12 hex characters of SHA-256), as printed by `aiwf hash`. Pins the exact
    /// text of a requirement or spec, so a later edit is detectable however the change was merged.
    ContentHash, r"^[0-9a-f]{12}$", "a 12-character content hash from `aiwf hash`"
);
pattern_string!(
    /// PRD business requirement id, e.g. `BR-12`.
    BrId, r"^BR-\d+$", "a requirement id like 'BR-12'"
);
pattern_string!(
    /// Spec acceptance scenario id, e.g. `S-3`.
    ScenarioId, r"^S-\d+$", "a scenario id like 'S-3'"
);
pattern_string!(
    /// Ticket reference within one spec: its two-digit filename prefix, e.g. `03`.
    TicketRef, r"^\d{2}$", "a two-digit ticket number like '03'"
);
pattern_string!(
    /// Any non-empty string.
    Text, r"\S", "a non-empty string"
);

/// A list with at least one entry.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "Vec<T>", bound(deserialize = "T: Deserialize<'de>"))]
pub struct NonEmpty<T>(Vec<T>);

impl<T> TryFrom<Vec<T>> for NonEmpty<T> {
    type Error = &'static str;
    fn try_from(items: Vec<T>) -> Result<Self, Self::Error> {
        if items.is_empty() { Err("must list at least one entry") } else { Ok(Self(items)) }
    }
}

impl<T> Deref for NonEmpty<T> {
    type Target = [T];
    fn deref(&self) -> &[T] {
        &self.0
    }
}

/// Lifecycle of a PRD or spec. Only `approved` documents feed the next stage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DocStatus {
    Draft,
    Approved,
}

// ---------------------------------------------------------------- aiwf.yaml

/// `aiwf.yaml` at the root of a project's docs repo.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct WorkflowConfig {
    /// The oldest aiwf this project works with, e.g. "0.2.0". Checked before the rest of the
    /// file (`config::load_workflow_config`); CI installs exactly this version.
    #[serde(default)]
    pub aiwf: Option<Text>,
    pub project: Slug,
    /// Agent-only folder of clean clones; a leading `~` is expanded.
    pub workspace: Text,
    /// Where the project's documents live: a git repo (the folder holding this file, the
    /// default) or a remote store's records synced into it ([`DocsConfig`]).
    pub docs: DocsConfig,
    pub repos: NonEmpty<Repo>,
    pub layers: NonEmpty<Layer>,
    /// The issue tracker requirements and bugs come from (`kind: jira | kan | linear | github |
    /// none`). Leave it out, with no `jira:` either, for no tracker.
    #[serde(default)]
    pub tracker: Option<Tracker>,
    /// Legacy Jira settings, from before `tracker:`. Still read; `tracker:` and an enabled
    /// `jira:` can't both be on ([`crate::tracker::conflict`]).
    #[serde(default)]
    pub jira: Option<Jira>,
    /// Claude Code's OS sandbox in the workspace: on by default, with the project's own openings.
    #[serde(default)]
    pub sandbox: Sandbox,
    /// Files the agent must never read in the workspace, e.g. `**/.env*`, and `!` exceptions
    /// ([`crate::deny`]).
    #[serde(default)]
    pub deny: Vec<DenyPattern>,
}

/// The `docs:` block: where the project's documents live, tagged by `store` (default `git`).
/// Behaviour per store lives in [`crate::docs_store`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "RawDocs")]
pub enum DocsConfig {
    /// The folder holding `aiwf.yaml` is a git repo; approval is merging into `baseBranch`.
    Git(GitDocs),
    /// A plain local folder with no git repo and no remote sync; approval is in-tree
    /// (`status: approved` set once the engineer approves).
    Local,
    /// The documents are cards on a Kan board, synced into the folder holding `aiwf.yaml` by
    /// `aiwf docs pull` and `aiwf docs publish`; approval is a label a person applies in Kan.
    Kan(KanDocs),
    /// The documents are Kan Project Documents on a board (versioned markdown with revisions),
    /// synced like `Kan`; approval is a reviewer saving `status: approved` in the document.
    KanDocuments(KanDocuments),
    /// The documents are issues in a Jira Cloud project; approval is a label a person applies.
    Jira(JiraDocs),
    /// The documents are pages in a Confluence Cloud space; approval is a page label.
    Confluence(ConfluenceDocs),
    /// The documents are issues in a Linear team; approval is a label a person applies.
    Linear(LinearDocs),
    /// The documents are GitHub Issues in a repo; approval is a label a person applies.
    GitHub(GitHubDocs),
}

/// Which store a `docs:` block names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DocsStoreKind {
    #[default]
    Git,
    Local,
    Kan,
    #[serde(rename = "kan-documents")]
    KanDocuments,
    Jira,
    Confluence,
    Linear,
    GitHub,
}

impl DocsStoreKind {
    /// True for remote stores synced with `aiwf docs pull` and `aiwf docs publish`.
    pub fn is_remote(self) -> bool {
        !matches!(self, Self::Git | Self::Local)
    }

    /// Short lowercase id; names the state file (`.aiwf/<id>-docs-state.json`).
    pub fn id(self) -> &'static str {
        match self {
            Self::Git => "git",
            Self::Local => "local",
            Self::Kan => "kan",
            Self::KanDocuments => "kan-documents",
            Self::Jira => "jira",
            Self::Confluence => "confluence",
            Self::Linear => "linear",
            Self::GitHub => "github",
        }
    }

    /// Human-readable name shown in doctor, skills and reports.
    pub fn label(self) -> &'static str {
        match self {
            Self::Git => "Git",
            Self::Local => "local folder",
            Self::Kan | Self::KanDocuments => "Kan",
            Self::Jira => "Jira",
            Self::Confluence => "Confluence",
            Self::Linear => "Linear",
            Self::GitHub => "GitHub Issues",
        }
    }

    /// Singular noun for one remote record ("card", "document", "issue", "page").
    pub fn record_word(self) -> &'static str {
        match self {
            Self::Kan => "card",
            Self::KanDocuments => "document",
            Self::Jira | Self::Linear | Self::GitHub => "issue",
            Self::Confluence => "page",
            Self::Git | Self::Local => "file",
        }
    }
}

impl DocsConfig {
    pub fn store(&self) -> DocsStoreKind {
        match self {
            Self::Git(_) => DocsStoreKind::Git,
            Self::Local => DocsStoreKind::Local,
            Self::Kan(_) => DocsStoreKind::Kan,
            Self::KanDocuments(_) => DocsStoreKind::KanDocuments,
            Self::Jira(_) => DocsStoreKind::Jira,
            Self::Confluence(_) => DocsStoreKind::Confluence,
            Self::Linear(_) => DocsStoreKind::Linear,
            Self::GitHub(_) => DocsStoreKind::GitHub,
        }
    }

    /// True when documents live in a remote store (Kan cards or documents, Jira, Confluence,
    /// Linear or GitHub Issues).
    pub fn is_remote(&self) -> bool {
        self.store().is_remote()
    }

    /// The git base branch, for `store: git`.
    pub fn base_branch(&self) -> Option<&BranchName> {
        match self {
            Self::Git(git) => Some(&git.base_branch),
            _ => None,
        }
    }

    /// The Kan settings, for `store: kan`.
    pub fn kan(&self) -> Option<&KanDocs> {
        match self {
            Self::Kan(kan) => Some(kan),
            _ => None,
        }
    }

    /// The Kan Project Documents settings, for `store: kan-documents`.
    pub fn kan_documents(&self) -> Option<&KanDocuments> {
        match self {
            Self::KanDocuments(kan) => Some(kan),
            _ => None,
        }
    }

    /// The Jira docs settings, for `store: jira`.
    pub fn jira(&self) -> Option<&JiraDocs> {
        match self {
            Self::Jira(jira) => Some(jira),
            _ => None,
        }
    }

    /// The Confluence docs settings, for `store: confluence`.
    pub fn confluence(&self) -> Option<&ConfluenceDocs> {
        match self {
            Self::Confluence(confluence) => Some(confluence),
            _ => None,
        }
    }

    /// The Linear docs settings, for `store: linear`.
    pub fn linear(&self) -> Option<&LinearDocs> {
        match self {
            Self::Linear(linear) => Some(linear),
            _ => None,
        }
    }

    /// The GitHub Issues docs settings, for `store: github`.
    pub fn github(&self) -> Option<&GitHubDocs> {
        match self {
            Self::GitHub(github) => Some(github),
            _ => None,
        }
    }

    /// The approval label name, for the remote docs stores that approve with a label (all but
    /// `kan-documents`, where approval is the document's own `status:`).
    pub fn approved_label(&self) -> Option<&str> {
        match self {
            Self::Kan(kan) => Some(&kan.approved_label),
            Self::Jira(jira) => Some(&jira.approved_label),
            Self::Confluence(confluence) => Some(&confluence.approved_label),
            Self::Linear(linear) => Some(&linear.approved_label),
            Self::GitHub(github) => Some(&github.approved_label),
            Self::KanDocuments(_) | Self::Git(_) | Self::Local => None,
        }
    }
}

/// `store: git` (the default): the docs repo's own settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitDocs {
    /// The branch approved PRDs and specs are merged into. "Approved" means on this branch:
    /// `/spec` builds only from PRDs here, and `/tickets` only from specs here.
    pub base_branch: BranchName,
}

/// `store: kan`: the board holding the documents, one card per file. The token is
/// `$AIWF_KAN_TOKEN`, as for the Kan tracker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KanDocs {
    /// The Kan instance. May be left out when `tracker.kind` is `kan`: the tracker's site is used.
    pub site: Option<Site>,
    /// The board's public id, from its URL (`/boards/<id>`).
    pub board: KanId,
    /// The list each kind of document goes in.
    pub lists: KanDocLists,
    /// The board label a person applies to approve a document. aiwf never applies it.
    pub approved_label: Text,
    /// The board label aiwf puts on every card it writes, so reviewers see what's waiting.
    pub draft_label: Option<Text>,
    /// Whether an approval applied with the same Kan account `aiwf` runs as counts. Off by
    /// default: the agent has that account's token, so it could otherwise approve its own work.
    pub allow_self_approval: bool,
}

/// `store: kan-documents`: the board whose Project Documents hold the files, one document per
/// file. The token is `$AIWF_KAN_TOKEN`, as for the Kan tracker. No lists or labels: a document is
/// approved when a reviewer saves it with `status: approved`, checked against its revisions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KanDocuments {
    /// The Kan instance. May be left out when `tracker.kind` is `kan`: the tracker's site is used.
    pub site: Option<Site>,
    /// The board (project) holding the documents: its public id, from its URL (`/boards/<id>`).
    pub board: KanId,
    /// Whether a revision saved with the Kan account `aiwf` runs as can approve. Off by default:
    /// the agent has that account's token, so it could otherwise approve its own work.
    pub allow_self_approval: bool,
}

/// `docs.lists`: list names on the docs board.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct KanDocLists {
    /// `ARCHITECTURE.md` and `architecture/*.md`.
    pub architecture: Text,
    /// Everything under `prds/`.
    pub prds: Text,
    /// Everything under `specs/` except tickets.
    pub specs: Text,
    /// `specs/*/tickets/*.md`. Defaults to the specs list; ticket cards are sub-issues of
    /// their spec's card either way.
    #[serde(default)]
    pub tickets: Option<Text>,
}

/// `store: jira`: documents stored as issues in a Jira Cloud project. Credentials: `jira.email` in
/// the personal config and `$AIWF_JIRA_TOKEN`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JiraDocs {
    /// The Jira site (e.g. `acme.atlassian.net`). Optional when the tracker is Jira.
    pub site: Option<Site>,
    /// The Jira project key holding the doc issues (e.g. `DOCS` or the tracker's project).
    /// Optional when the tracker is Jira.
    pub project: Option<JiraProjectKey>,
    /// Issue type for created doc issues (defaults to `Task`, or the Jira tracker's `issueTypes.task`).
    pub issue_type: Option<Text>,
    /// Label applied to every doc issue so docs stay separate from sprint tickets (default `aiwf-doc`).
    pub scope_label: Option<Text>,
    /// The label a reviewer applies in Jira to approve a document. aiwf never applies it.
    pub approved_label: Text,
    /// Optional label aiwf puts on every doc issue it writes.
    pub draft_label: Option<Text>,
    /// Whether an approval applied with aiwf's own Jira account counts.
    pub allow_self_approval: bool,
}

/// `store: confluence`: documents stored as pages in a Confluence Cloud space. Credentials:
/// `confluence.email` (or `jira.email`) in personal config and `$AIWF_CONFLUENCE_TOKEN` (or
/// `$AIWF_JIRA_TOKEN`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfluenceDocs {
    /// The Atlassian site (e.g. `acme.atlassian.net`). Optional when the tracker is Jira.
    pub site: Option<Site>,
    /// Confluence space key (e.g. `DOCS`).
    pub space: Text,
    /// Optional parent page id under which all doc pages are created.
    pub parent_page_id: Option<Text>,
    /// Page label a reviewer applies in Confluence to approve a document.
    pub approved_label: Text,
    /// Optional page label aiwf puts on every page it writes.
    pub draft_label: Option<Text>,
    /// Whether an approval applied with aiwf's own Atlassian account counts.
    pub allow_self_approval: bool,
}

/// `store: linear`: documents stored as issues in a Linear team. Token: `$AIWF_LINEAR_TOKEN`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinearDocs {
    /// Linear team key (e.g. `ENG`). Optional when `tracker.kind` is `linear`.
    pub team: Option<TeamKey>,
    /// Optional workflow state new doc issues start in.
    pub state: Option<Text>,
    /// Label applied to every doc issue so docs stay separate from sprint issues (default `aiwf-doc`).
    pub scope_label: Option<Text>,
    /// The label a reviewer applies in Linear to approve a document.
    pub approved_label: Text,
    /// Optional label aiwf puts on every doc issue it writes.
    pub draft_label: Option<Text>,
    /// Whether an approval applied with aiwf's own Linear account counts.
    pub allow_self_approval: bool,
}

/// `store: github`: documents stored as GitHub Issues in a repo. Token: `$AIWF_GITHUB_TOKEN` (or
/// `gh auth token`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitHubDocs {
    /// GitHub repo `owner/name`. Optional when `tracker.kind` is `github`.
    pub repo: Option<GitHubRepo>,
    /// Label applied to every doc issue so docs stay separate from code issues (default `aiwf-doc`).
    pub scope_label: Option<Text>,
    /// The label a reviewer applies on GitHub to approve a document.
    pub approved_label: Text,
    /// Optional label aiwf puts on every doc issue it writes.
    pub draft_label: Option<Text>,
    /// Whether an approval applied with aiwf's own GitHub account counts.
    pub allow_self_approval: bool,
}

/// The `docs:` block as written, before it's checked against its `store`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct RawDocs {
    #[serde(default)]
    store: DocsStoreKind,
    base_branch: Option<BranchName>,
    site: Option<Site>,
    board: Option<KanId>,
    lists: Option<KanDocLists>,
    project: Option<JiraProjectKey>,
    issue_type: Option<Text>,
    space: Option<Text>,
    parent_page_id: Option<Text>,
    team: Option<TeamKey>,
    state: Option<Text>,
    repo: Option<GitHubRepo>,
    scope_label: Option<Text>,
    approved_label: Option<Text>,
    draft_label: Option<Text>,
    allow_self_approval: Option<bool>,
}

impl TryFrom<RawDocs> for DocsConfig {
    type Error = String;
    fn try_from(raw: RawDocs) -> Result<Self, String> {
        let store = raw.store;
        // Every optional field paired with which store(s) allow it.
        let checks: [(&str, bool, &[DocsStoreKind], &str); 15] = [
            ("baseBranch", raw.base_branch.is_some(), &[DocsStoreKind::Git], "store: git"),
            (
                "site",
                raw.site.is_some(),
                &[DocsStoreKind::Kan, DocsStoreKind::KanDocuments, DocsStoreKind::Jira, DocsStoreKind::Confluence],
                "store: kan, kan-documents, jira or confluence",
            ),
            ("board", raw.board.is_some(), &[DocsStoreKind::Kan, DocsStoreKind::KanDocuments], "store: kan or kan-documents"),
            ("lists", raw.lists.is_some(), &[DocsStoreKind::Kan], "store: kan"),
            ("project", raw.project.is_some(), &[DocsStoreKind::Jira], "store: jira"),
            ("issueType", raw.issue_type.is_some(), &[DocsStoreKind::Jira], "store: jira"),
            ("space", raw.space.is_some(), &[DocsStoreKind::Confluence], "store: confluence"),
            ("parentPageId", raw.parent_page_id.is_some(), &[DocsStoreKind::Confluence], "store: confluence"),
            ("team", raw.team.is_some(), &[DocsStoreKind::Linear], "store: linear"),
            ("state", raw.state.is_some(), &[DocsStoreKind::Linear], "store: linear"),
            ("repo", raw.repo.is_some(), &[DocsStoreKind::GitHub], "store: github"),
            ("scopeLabel", raw.scope_label.is_some(), &[DocsStoreKind::Jira, DocsStoreKind::Linear, DocsStoreKind::GitHub], "store: jira, linear or github"),
            (
                "approvedLabel",
                raw.approved_label.is_some(),
                &[DocsStoreKind::Kan, DocsStoreKind::Jira, DocsStoreKind::Confluence, DocsStoreKind::Linear, DocsStoreKind::GitHub],
                "label-approved docs stores (kan, jira, confluence, linear, github)",
            ),
            (
                "draftLabel",
                raw.draft_label.is_some(),
                &[DocsStoreKind::Kan, DocsStoreKind::Jira, DocsStoreKind::Confluence, DocsStoreKind::Linear, DocsStoreKind::GitHub],
                "label-approved docs stores (kan, jira, confluence, linear, github)",
            ),
            (
                "allowSelfApproval",
                raw.allow_self_approval.is_some(),
                &[DocsStoreKind::Kan, DocsStoreKind::KanDocuments, DocsStoreKind::Jira, DocsStoreKind::Confluence, DocsStoreKind::Linear, DocsStoreKind::GitHub],
                "remote docs stores (kan, kan-documents, jira, confluence, linear, github)",
            ),
        ];
        if let Some((field, _, _, allowed)) = checks.iter().find(|(_, set, stores, _)| *set && !stores.contains(&store)) {
            return Err(format!("`{field}` is only for `{allowed}`; remove it or change `docs.store`"));
        }
        let missing = |field: &str| format!("missing field `{field}` (needed with `store: {}`)", store.id());
        match store {
            DocsStoreKind::Git => {
                let base_branch = raw.base_branch.ok_or("missing field `baseBranch` (or set `store: local | kan | kan-documents | jira | confluence | linear | github`)")?;
                Ok(Self::Git(GitDocs { base_branch }))
            }
            DocsStoreKind::Local => Ok(Self::Local),
            DocsStoreKind::Kan => Ok(Self::Kan(KanDocs {
                site: raw.site,
                board: raw.board.ok_or_else(|| missing("board"))?,
                lists: raw.lists.ok_or_else(|| missing("lists"))?,
                approved_label: raw.approved_label.ok_or_else(|| missing("approvedLabel"))?,
                draft_label: raw.draft_label,
                allow_self_approval: raw.allow_self_approval.unwrap_or(false),
            })),
            DocsStoreKind::KanDocuments => Ok(Self::KanDocuments(KanDocuments {
                site: raw.site,
                board: raw.board.ok_or_else(|| missing("board"))?,
                allow_self_approval: raw.allow_self_approval.unwrap_or(false),
            })),
            DocsStoreKind::Jira => Ok(Self::Jira(JiraDocs {
                site: raw.site,
                project: raw.project,
                issue_type: raw.issue_type,
                scope_label: raw.scope_label,
                approved_label: raw.approved_label.ok_or_else(|| missing("approvedLabel"))?,
                draft_label: raw.draft_label,
                allow_self_approval: raw.allow_self_approval.unwrap_or(false),
            })),
            DocsStoreKind::Confluence => Ok(Self::Confluence(ConfluenceDocs {
                site: raw.site,
                space: raw.space.ok_or_else(|| missing("space"))?,
                parent_page_id: raw.parent_page_id,
                approved_label: raw.approved_label.ok_or_else(|| missing("approvedLabel"))?,
                draft_label: raw.draft_label,
                allow_self_approval: raw.allow_self_approval.unwrap_or(false),
            })),
            DocsStoreKind::Linear => Ok(Self::Linear(LinearDocs {
                team: raw.team,
                state: raw.state,
                scope_label: raw.scope_label,
                approved_label: raw.approved_label.ok_or_else(|| missing("approvedLabel"))?,
                draft_label: raw.draft_label,
                allow_self_approval: raw.allow_self_approval.unwrap_or(false),
            })),
            DocsStoreKind::GitHub => Ok(Self::GitHub(GitHubDocs {
                repo: raw.repo,
                scope_label: raw.scope_label,
                approved_label: raw.approved_label.ok_or_else(|| missing("approvedLabel"))?,
                draft_label: raw.draft_label,
                allow_self_approval: raw.allow_self_approval.unwrap_or(false),
            })),
        }
    }
}

/// One git repo the agent reads. Its name is its folder name in the workspace.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Repo {
    pub name: RepoName,
    pub remote: RemoteUrl,
    pub base_branch: BranchName,
    pub language: Text,
    #[serde(default)]
    pub role: Option<Text>,
}

/// One kind of contract a spec defines (database, API, events, a client app…).
/// The spec gets one Contract section per layer, and tickets are grouped by layer.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Layer {
    pub id: Slug,
    pub name: Text,
    /// Repos a ticket in this layer may target.
    pub repos: NonEmpty<RepoName>,
    /// How contracts in this layer are written, e.g. "Entity diff and an additive migration".
    pub contract: Text,
    /// Ticket title prefix, e.g. "[Backend]".
    pub surface: Text,
    /// Tracker labels for this layer's tickets. `jiraLabels` is the older name, still read.
    #[serde(default, alias = "jiraLabels")]
    pub labels: Vec<Text>,
}

/// The `tracker:` block: which issue tracker the project uses, tagged by `kind`. Each backend's
/// fields sit beside `kind`, and each has its own `enabled` (default true), so a filled-in block
/// can be switched off without deleting it. Behaviour per backend lives in [`crate::tracker`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Tracker {
    /// No tracker: the skills work from pasted text and end with a to-do list.
    #[serde(rename = "none")]
    Off,
    Jira(Jira),
    Kan(Kan),
    Linear(Linear),
    GitHub(GitHub),
}

/// Jira Cloud (`kind: jira`, or the legacy top-level `jira:`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Jira {
    /// When false, nothing reads or writes Jira: skills take pasted ticket text and end with a
    /// "tracker to-do" list instead, and `aiwf issue` refuses to run. Defaults to true.
    #[serde(default = "enabled_by_default")]
    pub enabled: bool,
    pub site: Text,
    /// Project where Epics and tickets are created.
    pub project: JiraProjectKey,
    /// Projects a requirement or bug may start from.
    pub intake_projects: NonEmpty<JiraProjectKey>,
    pub issue_types: IssueTypes,
    pub links: LinkTypes,
    pub clarification_status: Text,
}

/// A Kan board (`kind: kan`), through Kan's REST API v1. The token is `$AIWF_KAN_TOKEN`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Kan {
    #[serde(default = "enabled_by_default")]
    pub enabled: bool,
    /// The Kan instance, e.g. `https://hasthiya-kan.vercel.app`.
    pub site: Site,
    /// The board's public id, from its URL (`/boards/<id>`).
    pub board: KanId,
    /// The list new cards go into unless `--status` names another.
    pub default_list: Text,
    /// The list for "waiting on answers to open questions".
    pub clarification_list: Text,
}

/// A Linear team (`kind: linear`), through Linear's GraphQL API. The token is `$AIWF_LINEAR_TOKEN`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Linear {
    #[serde(default = "enabled_by_default")]
    pub enabled: bool,
    /// The team issues are created in and listed from.
    pub team: TeamKey,
    /// The workflow state new issues start in. Leave it out for the team's default.
    #[serde(default)]
    pub default_state: Option<Text>,
    /// The workflow state for "waiting on answers to open questions".
    pub clarification_state: Text,
}

/// GitHub Issues on one repo (`kind: github`). The token is `$AIWF_GITHUB_TOKEN`, else
/// `gh auth token`. Issues have only open and closed states, so "waiting on answers" is a label.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct GitHub {
    #[serde(default = "enabled_by_default")]
    pub enabled: bool,
    /// The repo whose issues the project uses, `owner/name`.
    pub repo: GitHubRepo,
    /// The label for "waiting on answers to open questions".
    pub clarification_label: Text,
}

fn enabled_by_default() -> bool {
    true
}

/// The workspace sandbox switch and what the project opens in it. When off, the agent can reach
/// the network and run `aiwf sync` itself; the permission rules and the guard hook still apply.
/// The openings only add to what sync allows; its fixed protections can't be lifted here.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Sandbox {
    #[serde(default = "enabled_by_default")]
    pub enabled: bool,
    /// Hosts the agent's shell may reach, besides the tracker's and docs store's.
    #[serde(default)]
    pub allowed_domains: Vec<Domain>,
    /// Commands that run outside the sandbox, each after the engineer approves it.
    #[serde(default)]
    pub excluded_commands: Vec<ExactCommand>,
}

impl Default for Sandbox {
    fn default() -> Self {
        Self { enabled: true, allowed_domains: Vec::new(), excluded_commands: Vec::new() }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IssueTypes {
    pub epic: Text,
    pub task: Text,
    pub bug: Text,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LinkTypes {
    pub blocks: Text,
    pub defect: Text,
}

// ---------------------------------------------------------------- per-user config

/// `~/.config/aiwf/config.yaml`: one person's machine-specific settings. Never committed.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct UserConfig {
    /// Rewrites applied to every repo's `remote` before cloning, e.g. for an SSH host alias.
    #[serde(default)]
    pub remote_rewrites: Vec<RemoteRewrite>,
    /// Where this person keeps each project's workspace, keyed by project id. Overrides
    /// `workspace` in that project's `aiwf.yaml`.
    #[serde(default)]
    pub workspaces: BTreeMap<String, Text>,
    /// This person's Jira login. The API token comes from `$AIWF_JIRA_TOKEN`, never this file.
    #[serde(default)]
    pub jira: Option<JiraUser>,
    /// This person's Confluence login (optional; falls back to `jira.email`). The API token comes
    /// from `$AIWF_CONFLUENCE_TOKEN` (or `$AIWF_JIRA_TOKEN`), never this file.
    #[serde(default)]
    pub confluence: Option<JiraUser>,
    /// Whether this machine is a Claude Code cloud VM ([`crate::cloud`]). Detected, never written
    /// in the file.
    #[serde(skip)]
    pub cloud: bool,
}

/// Who `aiwf issue` acts as in a Jira project.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JiraUser {
    pub email: Text,
}

/// Replaces the prefix `from` of a remote URL with `to`, like git's `url.<to>.insteadOf <from>`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RemoteRewrite {
    pub from: Text,
    pub to: RemoteUrl,
}

impl UserConfig {
    /// The URL this person should clone `remote` from. The longest matching `from` prefix wins.
    pub fn resolve_remote(&self, remote: &str) -> String {
        self.remote_rewrites
            .iter()
            .filter(|rewrite| remote.starts_with(&*rewrite.from))
            .max_by_key(|rewrite| rewrite.from.len())
            .map_or_else(|| remote.to_owned(), |rewrite| format!("{}{}", rewrite.to, &remote[rewrite.from.len()..]))
    }
}

// ---------------------------------------------------------------- document headers

/// Header of `prds/<area>/prd.md`. One PRD per feature area, amended over time.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrdHeader {
    pub area: Slug,
    pub title: Text,
    pub status: DocStatus,
    /// Tracker issues whose requirements this PRD records.
    #[serde(default)]
    pub sources: Vec<IssueKey>,
}

/// The PRD a spec builds on: its area, and each in-scope requirement with the hash of its text
/// when the spec was written (`aiwf hash prd <area>`).
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrdRef {
    pub area: Slug,
    pub brs: BTreeMap<BrId, ContentHash>,
}

/// An in-scope requirement the spec deliberately leaves out.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeferredBr {
    pub id: BrId,
    pub reason: Text,
}

/// Header of `specs/<KEY>-<slug>/spec.md`.
/// A spec cites an approved PRD (`prd`) or explains why it doesn't (`prdOverride`).
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SpecHeader {
    pub key: IssueKey,
    pub title: Text,
    pub status: DocStatus,
    /// `feature` (from `/spec`) or `bug` (from `/bug-spec`). Defaults to `feature`.
    #[serde(default)]
    pub kind: SpecKind,
    /// `lite` (at most two tickets, QA ticket optional) or `full`. Defaults to `full`.
    #[serde(default)]
    pub size: SpecSize,
    #[serde(default)]
    pub prd: Option<PrdRef>,
    #[serde(default)]
    pub prd_override: Option<Text>,
    #[serde(default)]
    pub deferred_brs: Vec<DeferredBr>,
    /// The branch and commit of every repo the spec was written against, keyed by repo name.
    /// The branch is pinned too, because a repo's base branch can change after the spec is written.
    pub repos: BTreeMap<String, RepoPin>,
}

/// How much process a change gets. See the size tiers in `skills/_reference/documents.md`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SpecSize {
    Lite,
    #[default]
    Full,
}

/// Which flow produced a spec.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SpecKind {
    #[default]
    Feature,
    Bug,
}

/// Where a repo was when a spec was written. `/spec` copies it from the workspace state.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RepoPin {
    pub branch: BranchName,
    pub commit: CommitSha,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TicketType {
    Task,
    Bug,
}

/// Header of `specs/<KEY>-<slug>/tickets/NN-<slug>.md`. The body becomes the issue description.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct TicketHeader {
    pub title: Text,
    /// A layer id from `aiwf.yaml`, or `qa` for the integration ticket.
    pub layer: Slug,
    /// Required for every layer except `qa`.
    #[serde(default)]
    pub repo: Option<RepoName>,
    #[serde(rename = "type")]
    pub kind: TicketType,
    pub labels: Vec<Text>,
    pub brs: Vec<BrId>,
    pub scenarios: Vec<ScenarioId>,
    #[serde(default)]
    pub blocked_by: Vec<TicketRef>,
    /// Hash of the spec it was written from (`aiwf hash spec <KEY>`). A changed spec makes it stale.
    pub spec_hash: ContentHash,
    /// The ticket's issue in the tracker, written back when it's pushed. `jiraKey` is the older
    /// name, still read.
    #[serde(default, alias = "jiraKey")]
    pub issue_key: Option<IssueKey>,
}

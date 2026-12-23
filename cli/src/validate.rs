//! `aiwf validate`: checks a docs repo's config, document headers and the references between them.

use crate::body::duplicates;
use crate::config::{CONFIG_FILE, load_workflow_config};
use crate::frontmatter::{parse_yaml, split};
use crate::issues::Issue;
use crate::schema::{PrdHeader, SpecHeader, TicketHeader, WorkflowConfig};
use regex::Regex;
use serde::de::DeserializeOwned;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::LazyLock;

/// The layer id reserved for the final integration ticket. It has no repo.
pub const QA_LAYER: &str = "qa";

static TICKET_FILENAME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\d{2}-[a-z0-9]+(?:-[a-z0-9]+)*\.md$").expect("valid pattern"));

/// A parsed document: its path relative to the docs repo root, header and body.
pub(crate) struct Doc<T> {
    pub(crate) file: String,
    pub(crate) header: T,
    pub(crate) body: String,
}

/// Validates a whole docs repo and returns every issue found, rather than stopping at the first:
/// structure first (schemas and references), then the approval and coverage gates
/// ([`crate::gates`]).
///
/// A config that fails its schema stops validation early, since every other check depends on it.
///
/// With `docs.store: kan`, a PRD or spec marked `status: approved` must also be exactly the text
/// approved in Kan at the last `aiwf docs pull` ([`crate::docs_store::approval_issues`]).
pub fn validate_docs_repo(root: &Path) -> Vec<Issue> {
    let config = match load_workflow_config(root) {
        Ok(config) => config,
        Err(issue) => return vec![issue],
    };
    let mut issues = validate_unapproved(root, &config);
    let documents: Vec<(String, String)> = prd_files(root)
        .into_iter()
        .chain(spec_files(root))
        .filter_map(|file| Some((file.clone(), std::fs::read_to_string(root.join(&file)).ok()?)))
        .collect();
    issues.extend(crate::docs_store::approval_issues(root, &config, &documents));
    issues
}

/// Every check but a remote docs store's approval, which only a publish and a reviewer can
/// satisfy: `aiwf docs publish` runs this, since publishing is how a document gets approved.
pub fn validate_unapproved(root: &Path, config: &WorkflowConfig) -> Vec<Issue> {
    let mut issues = check_config(config);
    let prds = parse_docs::<PrdHeader>(root, &prd_files(root), &mut issues);
    let specs = parse_docs::<SpecHeader>(root, &spec_files(root), &mut issues);
    let tickets = parse_docs::<TicketHeader>(root, &ticket_files(root), &mut issues);

    issues.extend(check_keys(&prds, &specs, &tickets, config));
    issues.extend(check_prds(&prds));
    issues.extend(check_specs(&specs, config));
    issues.extend(check_tickets(&tickets, &specs, config));
    issues.extend(crate::gates::check_gates(&prds, &specs, &tickets));
    issues.extend(check_architecture_sections(root));
    issues
}

/// The `##` sections of `ARCHITECTURE.md` the skills look up by name (`documents.md` lists what
/// each holds). A heading counts when it contains the name, e.g. "Money: who owns it".
pub const ARCHITECTURE_SECTIONS: &[&str] = &[
    "Hard rules",
    "Money",
    "Data model and ownership",
    "How services communicate",
    "Clients",
    "Where things live",
    "Known contradictions",
];

/// Warns for each section the skills need that `ARCHITECTURE.md` lacks. A repo without the file
/// gets no warning here: `aiwf doctor` reports that, since a new project starts without one.
fn check_architecture_sections(root: &Path) -> Vec<Issue> {
    const FILE: &str = "ARCHITECTURE.md";
    let Ok(text) = std::fs::read_to_string(root.join(FILE)) else { return Vec::new() };
    let headings: Vec<String> =
        text.lines().filter_map(|line| line.strip_prefix("## ")).map(str::to_lowercase).collect();
    ARCHITECTURE_SECTIONS
        .iter()
        .filter(|section| !headings.iter().any(|heading| heading.contains(&section.to_lowercase())))
        .map(|section| Issue::warning(FILE, format!("has no `## {section}` section; the skills look it up by that heading")))
        .collect()
}

fn check_config(config: &WorkflowConfig) -> Vec<Issue> {
    let mut issues = Vec::new();
    let repo_names: HashSet<&str> = config.repos.iter().map(|repo| &*repo.name).collect();

    for name in duplicates(config.repos.iter().map(|repo| &*repo.name)) {
        issues.push(Issue::error(CONFIG_FILE, format!("repo '{name}' is declared more than once")));
    }
    for id in duplicates(config.layers.iter().map(|layer| &*layer.id)) {
        issues.push(Issue::error(CONFIG_FILE, format!("layer '{id}' is declared more than once")));
    }
    for layer in config.layers.iter() {
        if &*layer.id == QA_LAYER {
            issues.push(Issue::error(CONFIG_FILE, format!("layer id '{QA_LAYER}' is reserved for the integration ticket")));
        }
        for repo in layer.repos.iter().filter(|repo| !repo_names.contains(&***repo)) {
            issues.push(Issue::error(
                CONFIG_FILE,
                format!("layer '{}' lists repo '{repo}', which isn't in repos", layer.id),
            ));
        }
    }
    for pattern in crate::deny::idle_exceptions(&config.deny) {
        issues.push(Issue::error(CONFIG_FILE, format!("deny: '{pattern}' does nothing: put it after the pattern it's an exception to")));
    }
    issues
}

/// Every key must be in the project's tracker style ([`crate::tracker::key_style`]): the schema
/// accepts any tracker's keys, so a Kan card id in a Jira project (or `AC-12` in a Kan one) is
/// caught here. PRD sources and spec keys may also be `DRAFT-n`; a ticket's `issueKey` is real.
fn check_keys(prds: &[Doc<PrdHeader>], specs: &[Doc<SpecHeader>], tickets: &[Doc<TicketHeader>], config: &WorkflowConfig) -> Vec<Issue> {
    let style = crate::tracker::key_style(config);
    let tracker = crate::tracker::configured(config).map_or("no issue tracker", |tracker| tracker.name());
    let wrong = |file: &str, field: &str, key: &str, draft: bool| {
        let draft = if draft { " or 'DRAFT-n'" } else { "" };
        Issue::error(file, format!("{field}: '{key}' isn't {}{draft} (this project uses {tracker})", style.describe()))
    };
    let mut issues = Vec::new();
    for doc in prds {
        for key in doc.header.sources.iter().filter(|key| !style.is_document_key(key)) {
            issues.push(wrong(&doc.file, "sources", key, true));
        }
    }
    for doc in specs.iter().filter(|doc| !style.is_document_key(&doc.header.key)) {
        issues.push(wrong(&doc.file, "key", &doc.header.key, true));
    }
    for doc in tickets {
        if let Some(key) = doc.header.issue_key.as_ref().filter(|key| !style.is_issue_key(key)) {
            issues.push(wrong(&doc.file, "issueKey", key, false));
        }
    }
    issues
}

fn check_prds(prds: &[Doc<PrdHeader>]) -> Vec<Issue> {
    prds.iter()
        .filter(|doc| folder_of(&doc.file) != &*doc.header.area)
        .map(|doc| {
            Issue::error(
                &doc.file,
                format!("area '{}' must match its folder name '{}'", doc.header.area, folder_of(&doc.file)),
            )
        })
        .collect()
}

fn check_specs(specs: &[Doc<SpecHeader>], config: &WorkflowConfig) -> Vec<Issue> {
    let mut issues = Vec::new();
    let repo_names: HashSet<&str> = config.repos.iter().map(|repo| &*repo.name).collect();

    for Doc { file, header: spec, .. } in specs {
        if !folder_of(file).starts_with(&format!("{}-", spec.key)) {
            issues.push(Issue::error(file, format!("folder name must start with '{}-'", spec.key)));
        }
        for repo in spec.repos.keys().filter(|repo| !repo_names.contains(repo.as_str())) {
            issues.push(Issue::error(file, format!("repos lists '{repo}', which isn't in aiwf.yaml")));
        }
    }
    issues
}

fn check_tickets(tickets: &[Doc<TicketHeader>], specs: &[Doc<SpecHeader>], config: &WorkflowConfig) -> Vec<Issue> {
    let mut issues = Vec::new();
    let layers: BTreeMap<&str, _> = config.layers.iter().map(|layer| (&*layer.id, layer)).collect();
    let spec_folders: HashSet<&str> = specs.iter().map(|doc| parent_of(&doc.file)).collect();

    let mut refs_by_spec: HashMap<&str, HashSet<&str>> = HashMap::new();
    for doc in tickets {
        refs_by_spec.entry(spec_folder_of_ticket(&doc.file)).or_default().insert(ticket_ref(&doc.file));
    }

    for Doc { file, header: ticket, .. } in tickets {
        let name = file_name(file);
        let spec_folder = spec_folder_of_ticket(file);

        if !TICKET_FILENAME.is_match(name) {
            issues.push(Issue::error(file, "filename must look like 'NN-short-name.md', e.g. '03-api-boost.md'"));
        }
        if !spec_folders.contains(spec_folder) {
            issues.push(Issue::error(file, format!("has no valid spec at {spec_folder}/spec.md")));
        }

        if &*ticket.layer == QA_LAYER {
            if ticket.repo.is_some() {
                issues.push(Issue::error(file, "the qa ticket must not target a repo"));
            }
        } else {
            match (layers.get(&*ticket.layer), &ticket.repo) {
                (None, _) => {
                    let declared: Vec<&str> = layers.keys().copied().chain([QA_LAYER]).collect();
                    issues.push(Issue::error(
                        file,
                        format!("layer '{}' isn't declared (declared: {})", ticket.layer, declared.join(", ")),
                    ));
                }
                (Some(layer), None) => issues.push(Issue::error(
                    file,
                    format!("layer '{}' needs a repo (one of: {})", ticket.layer, join(&layer.repos)),
                )),
                (Some(layer), Some(repo)) if !layer.repos.contains(repo) => issues.push(Issue::error(
                    file,
                    format!(
                        "repo '{repo}' isn't allowed for layer '{}' (allowed: {})",
                        ticket.layer,
                        join(&layer.repos)
                    ),
                )),
                _ => {}
            }
        }

        let siblings = refs_by_spec.get(spec_folder);
        for blocker in &ticket.blocked_by {
            if &**blocker == ticket_ref(file) {
                issues.push(Issue::error(file, "a ticket can't block itself"));
            } else if !siblings.is_some_and(|refs| refs.contains(&**blocker)) {
                issues.push(Issue::error(file, format!("blockedBy '{blocker}' isn't a ticket in this spec")));
            }
        }
    }
    issues
}

/// Parses each file's YAML header, recording an issue for any file that fails.
fn parse_docs<T: DeserializeOwned>(root: &Path, files: &[String], issues: &mut Vec<Issue>) -> Vec<Doc<T>> {
    let mut docs = Vec::new();
    for file in files {
        let parsed = std::fs::read_to_string(root.join(file))
            .map_err(|error| format!("can't be read: {error}"))
            .and_then(|text| split(&text).map(|(header, body)| (header.to_owned(), body.to_owned())))
            .and_then(|(header, body)| parse_yaml::<T>(&header).map(|header| (header, body)));
        match parsed {
            Ok((header, body)) => docs.push(Doc { file: file.clone(), header, body }),
            Err(message) => issues.push(Issue::error(file, message)),
        }
    }
    docs
}

/// `prds/<area>/prd.md` for every area folder that has one.
fn prd_files(root: &Path) -> Vec<String> {
    subdirs(&root.join("prds"))
        .into_iter()
        .map(|area| format!("prds/{area}/prd.md"))
        .filter(|file| root.join(file).is_file())
        .collect()
}

/// `specs/<folder>/spec.md` for every spec folder that has one.
fn spec_files(root: &Path) -> Vec<String> {
    subdirs(&root.join("specs"))
        .into_iter()
        .map(|folder| format!("specs/{folder}/spec.md"))
        .filter(|file| root.join(file).is_file())
        .collect()
}

/// Every `specs/<folder>/tickets/*.md`, whether or not its spec exists.
fn ticket_files(root: &Path) -> Vec<String> {
    subdirs(&root.join("specs"))
        .into_iter()
        .flat_map(|folder| {
            let tickets = root.join("specs").join(&folder).join("tickets");
            entries(&tickets, |path| path.is_file() && path.extension().is_some_and(|ext| ext == "md"))
                .into_iter()
                .map(move |name| format!("specs/{folder}/tickets/{name}"))
        })
        .collect()
}

fn subdirs(dir: &Path) -> Vec<String> {
    entries(dir, Path::is_dir)
}

/// Sorted names of the entries in `dir` that satisfy `keep`. Empty if `dir` doesn't exist.
fn entries(dir: &Path, keep: impl Fn(&Path) -> bool) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| keep(&entry.path()))
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect();
    names.sort();
    names
}

fn join(items: &[impl std::fmt::Display]) -> String {
    items.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ")
}

/// `specs/AC-1-x/tickets/01-a.md` → `01-a.md`
fn file_name(file: &str) -> &str {
    file.rsplit('/').next().unwrap_or(file)
}

/// `specs/AC-1-x/tickets/01-a.md` → `01`
fn ticket_ref(file: &str) -> &str {
    file_name(file).get(..2).unwrap_or("")
}

/// `prds/rider-earnings/prd.md` → `prds/rider-earnings`
fn parent_of(file: &str) -> &str {
    file.rsplit_once('/').map_or("", |(parent, _)| parent)
}

/// `prds/rider-earnings/prd.md` → `rider-earnings`
fn folder_of(file: &str) -> &str {
    file_name(parent_of(file))
}

/// `specs/AC-1-x/tickets/01-a.md` → `specs/AC-1-x`
pub(crate) fn spec_folder_of_ticket(file: &str) -> &str {
    parent_of(parent_of(file))
}

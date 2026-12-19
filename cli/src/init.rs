//! `aiwf init`: sets up a docs repo from the templates compiled into this binary, and
//! `aiwf init --user`: writes this person's config template.
//!
//! Every file has an owner. **Project** files (`aiwf.yaml`, `ARCHITECTURE.md`, `CODEOWNERS`) are
//! starting points the project fills in: written when missing, never touched after. **Managed**
//! files (the CI check) belong to aiwf: re-running `aiwf init` refreshes them to this binary's
//! copy, so a project picks up a fixed CI check by updating aiwf and running `aiwf init` again.
//!
//! With `--docs-store <remote store>` (e.g. `kan`, `kan-documents`) or `local` the folder isn't a
//! git repo: `aiwf.yaml` gets that store's `docs:` block, and the git-only files (CODEOWNERS, the
//! CI check) are left out.

use crate::release::{SOURCE, Version};
use crate::schema::DocsStoreKind;
use anyhow::{Context, bail};
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};

/// The first line of every managed file. A file at a managed path without it is someone's own,
/// and is kept.
pub const MANAGED_MARKER: &str = "# Managed by aiwf.";

/// Who owns a file `aiwf init` writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Owner {
    /// Written once, then the project's to edit.
    Project,
    /// Rewritten by every `aiwf init`; never edited by hand.
    Managed,
}

/// One file of the docs repo scaffold: its path in the repo, its template and its owner.
pub struct Scaffold {
    pub path: &'static str,
    template: &'static str,
    pub owner: Owner,
}

impl Scaffold {
    /// The file's contents as this binary writes them, for a git docs repo.
    pub fn render(&self) -> String {
        render(self.template, DocsStoreKind::Git)
    }

    /// Whether a docs folder on `store` gets this file: CODEOWNERS and the CI check are git's.
    fn wanted(&self, store: DocsStoreKind) -> bool {
        store == DocsStoreKind::Git || !self.path.starts_with(".github/")
    }
}

/// Every file `aiwf init` writes into a docs repo.
pub const SCAFFOLD: &[Scaffold] = &[
    Scaffold { path: "aiwf.yaml", template: include_str!("../../templates/aiwf.yaml"), owner: Owner::Project },
    Scaffold { path: "ARCHITECTURE.md", template: include_str!("../../templates/ARCHITECTURE.md"), owner: Owner::Project },
    Scaffold { path: ".github/CODEOWNERS", template: include_str!("../../templates/CODEOWNERS"), owner: Owner::Project },
    Scaffold {
        path: ".github/workflows/docs-check.yml",
        template: include_str!("../../templates/docs-check.yml"),
        owner: Owner::Managed,
    },
];

/// Folders the skills write into. Created with a `.gitkeep` when missing, so git tracks them.
pub const FOLDERS: &[&str] = &["architecture", "prds", "specs"];

/// `templates/user-config.yaml`: the personal config `aiwf init --user` writes.
pub const USER_CONFIG_TEMPLATE: &str = include_str!("../../templates/user-config.yaml");

/// The scaffold file at `path`.
pub fn scaffold(path: &str) -> &'static Scaffold {
    SCAFFOLD.iter().find(|file| file.path == path).expect("a scaffold path")
}

/// `aiwf.yaml` as `aiwf init` writes it.
pub fn workflow_template() -> String {
    scaffold(crate::config::CONFIG_FILE).render()
}

/// `aiwf.yaml` as `aiwf init --docs-store <store>` writes it.
pub fn workflow_template_for(store: DocsStoreKind) -> String {
    render(scaffold(crate::config::CONFIG_FILE).template, store)
}

/// The `docs:` block of `aiwf.yaml`, per store.
const DOCS_BLOCK_GIT: &str = include_str!("../../templates/docs-store-git.yaml");
const DOCS_BLOCK_LOCAL: &str = include_str!("../../templates/docs-store-local.yaml");
const DOCS_BLOCK_KAN: &str = include_str!("../../templates/docs-store-kan.yaml");
const DOCS_BLOCK_KAN_DOCUMENTS: &str = include_str!("../../templates/docs-store-kan-documents.yaml");
const DOCS_BLOCK_JIRA: &str = include_str!("../../templates/docs-store-jira.yaml");
const DOCS_BLOCK_CONFLUENCE: &str = include_str!("../../templates/docs-store-confluence.yaml");
const DOCS_BLOCK_LINEAR: &str = include_str!("../../templates/docs-store-linear.yaml");
const DOCS_BLOCK_GITHUB: &str = include_str!("../../templates/docs-store-github.yaml");

fn render(template: &str, store: DocsStoreKind) -> String {
    let docs_block = match store {
        DocsStoreKind::Git => DOCS_BLOCK_GIT,
        DocsStoreKind::Local => DOCS_BLOCK_LOCAL,
        DocsStoreKind::Kan => DOCS_BLOCK_KAN,
        DocsStoreKind::KanDocuments => DOCS_BLOCK_KAN_DOCUMENTS,
        DocsStoreKind::Jira => DOCS_BLOCK_JIRA,
        DocsStoreKind::Confluence => DOCS_BLOCK_CONFLUENCE,
        DocsStoreKind::Linear => DOCS_BLOCK_LINEAR,
        DocsStoreKind::GitHub => DOCS_BLOCK_GITHUB,
    };
    template
        .replace("{{aiwf_version}}", &Version::current().to_string())
        .replace("{{aiwf_source}}", SOURCE)
        .replace("{{docs_block}}", docs_block)
}

/// What `aiwf init` did with one file or folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Created,
    /// A managed file refreshed to this binary's copy.
    Updated,
    /// Already as this binary would write it.
    Unchanged,
    /// The project's own file, left alone.
    Kept,
}

impl Outcome {
    pub fn label(self) -> &'static str {
        match self {
            Self::Created => "created",
            Self::Updated => "updated",
            Self::Unchanged => "unchanged",
            Self::Kept => "kept",
        }
    }
}

/// Creates or refreshes the docs repo scaffold in `docs`, creating the folder if needed, and
/// returns what happened to each path. Safe to run again at any time.
pub fn init_docs_repo(docs: &Path) -> anyhow::Result<Vec<(String, Outcome)>> {
    init_docs_folder(docs, DocsStoreKind::Git)
}

/// [`init_docs_repo`] for a docs folder on `store`. For any store but git: that store's `docs:`
/// block, no CODEOWNERS or CI check, and no `.gitkeep` files.
pub fn init_docs_folder(docs: &Path, store: DocsStoreKind) -> anyhow::Result<Vec<(String, Outcome)>> {
    std::fs::create_dir_all(docs).with_context(|| format!("can't create {}", docs.display()))?;
    let mut outcomes = Vec::new();
    for file in SCAFFOLD.iter().filter(|file| file.wanted(store)) {
        let path = docs.join(file.path);
        let wanted = render(file.template, store);
        let outcome = match std::fs::read_to_string(&path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                write_new(&path, &wanted)?;
                Outcome::Created
            }
            Err(error) => return Err(error).with_context(|| format!("can't read {}", path.display())),
            Ok(existing) if existing == wanted => Outcome::Unchanged,
            Ok(existing) if file.owner == Owner::Managed && existing.starts_with(MANAGED_MARKER) => {
                std::fs::write(&path, &wanted).with_context(|| format!("can't write {}", path.display()))?;
                Outcome::Updated
            }
            Ok(_) => Outcome::Kept,
        };
        outcomes.push((file.path.to_owned(), outcome));
    }
    for folder in FOLDERS {
        let path = docs.join(folder);
        let outcome = if path.is_dir() {
            Outcome::Kept
        } else if store == DocsStoreKind::Git {
            write_new(&path.join(".gitkeep"), "")?;
            Outcome::Created
        } else {
            std::fs::create_dir_all(&path).with_context(|| format!("can't create {}", path.display()))?;
            Outcome::Created
        };
        outcomes.push((format!("{folder}/"), outcome));
    }
    Ok(outcomes)
}

/// Writes the personal config template to `path`, creating its folder. Refuses if it exists.
pub fn write_user_config(path: &Path) -> anyhow::Result<PathBuf> {
    write_new(path, USER_CONFIG_TEMPLATE)?;
    Ok(path.to_owned())
}

/// Creates `path` with `contents`, and its parent folders. Refuses if it already exists.
fn write_new(path: &Path, contents: &str) -> anyhow::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).with_context(|| format!("can't create {}", parent.display()))?;
    }
    let mut file = match OpenOptions::new().write(true).create_new(true).open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            bail!("{} already exists; aiwf never overwrites it", path.display())
        }
        Err(error) => return Err(error).with_context(|| format!("can't create {}", path.display())),
    };
    file.write_all(contents.as_bytes()).with_context(|| format!("can't write {}", path.display()))
}

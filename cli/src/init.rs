//! `aiwf init`: sets up a docs repo from the templates compiled into this binary, and
//! `aiwf init --user`: writes this person's config template.
//!
//! Every file has an owner. **Project** files (`aiwf.yaml`, `ARCHITECTURE.md`, `CODEOWNERS`) are
//! starting points the project fills in: written when missing, never touched after. **Managed**
//! files (the CI check) belong to aiwf: re-running `aiwf init` refreshes them to this binary's
//! copy, so a project picks up a fixed CI check by updating aiwf and running `aiwf init` again.

use crate::release::{SOURCE, Version};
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
    /// The file's contents as this binary writes them.
    pub fn render(&self) -> String {
        render(self.template)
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

fn render(template: &str) -> String {
    template.replace("{{aiwf_version}}", &Version::current().to_string()).replace("{{aiwf_source}}", SOURCE)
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
    std::fs::create_dir_all(docs).with_context(|| format!("can't create {}", docs.display()))?;
    let mut outcomes = Vec::new();
    for file in SCAFFOLD {
        let path = docs.join(file.path);
        let wanted = file.render();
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
        } else {
            write_new(&path.join(".gitkeep"), "")?;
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

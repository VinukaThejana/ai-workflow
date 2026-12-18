//! The local working copy of a remote docs store: which paths it manages, and reading and writing
//! them safely. `aiwf docs pull` and `publish` run outside the sandbox, on a folder the agent can
//! write, so they never follow a symlink or a hard link the agent planted: a card can't write
//! outside the docs folder, and publishing can't upload a file from elsewhere.

use anyhow::{Context, Result, bail};
use regex::Regex;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// A path a remote store may hold: `ARCHITECTURE.md`, or a `.md` file under `architecture/`,
/// `prds/` or `specs/`. Every folder and file name starts with a letter or digit, so no `..`, no
/// hidden files, and no absolute paths.
static MANAGED_PATH: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:ARCHITECTURE\.md|(?:architecture|prds|specs)/(?:[A-Za-z0-9][A-Za-z0-9._-]*/)*[A-Za-z0-9][A-Za-z0-9._-]*\.md)$")
        .expect("valid pattern")
});

/// The top-level folders a remote store manages, besides `ARCHITECTURE.md`.
const ROOTS: &[&str] = &["architecture", "prds", "specs"];

/// Which kind of document a path holds; each goes in its own list (or collection) remotely.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Collection {
    Architecture,
    Prds,
    Specs,
    Tickets,
}

/// Whether `path` (relative, `/`-separated) is one a remote store may hold.
pub fn is_managed_path(path: &str) -> bool {
    MANAGED_PATH.is_match(path)
}

/// The collection a managed path belongs to.
pub fn collection_of(path: &str) -> Collection {
    let parts: Vec<&str> = path.split('/').collect();
    match parts.as_slice() {
        ["ARCHITECTURE.md"] | ["architecture", ..] => Collection::Architecture,
        ["prds", ..] => Collection::Prds,
        ["specs", _, "tickets", ..] => Collection::Tickets,
        _ => Collection::Specs,
    }
}

/// `specs/<folder>/spec.md` for a ticket path, the card its card hangs under.
pub fn spec_of_ticket(path: &str) -> Option<String> {
    let parts: Vec<&str> = path.split('/').collect();
    match parts.as_slice() {
        ["specs", folder, "tickets", _] => Some(format!("specs/{folder}/spec.md")),
        _ => None,
    }
}

/// Whether the file carries a `status:` the approval label decides: a PRD or a spec.
pub fn has_status(path: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    matches!(parts.as_slice(), ["prds", _, "prd.md"] | ["specs", _, "spec.md"])
}

/// Every managed file under `root`, sorted, and the managed-looking paths refused because they
/// are symlinks. Folders reached through a symlink are never entered.
pub fn managed_files(root: &Path) -> (Vec<String>, Vec<String>) {
    let (mut files, mut refused) = (Vec::new(), Vec::new());
    match std::fs::symlink_metadata(root.join("ARCHITECTURE.md")) {
        Ok(meta) if meta.file_type().is_symlink() => refused.push("ARCHITECTURE.md".to_owned()),
        Ok(meta) if meta.is_file() => files.push("ARCHITECTURE.md".to_owned()),
        _ => {}
    }
    let mut stack: Vec<String> = ROOTS.iter().map(|root| (*root).to_owned()).collect();
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(root.join(&dir)) else { continue };
        for entry in entries.flatten() {
            let Some(name) = entry.file_name().to_str().map(ToOwned::to_owned) else { continue };
            let path = format!("{dir}/{name}");
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_symlink() {
                if is_managed_path(&path) || !name.starts_with('.') {
                    refused.push(path);
                }
            } else if kind.is_dir() {
                if !name.starts_with('.') {
                    stack.push(path);
                }
            } else if is_managed_path(&path) {
                files.push(path);
            }
        }
    }
    files.sort();
    refused.sort();
    (files, refused)
}

/// The text of `root/path`, or `None` if it doesn't exist. Refuses a symlink, a file with more
/// than one hard link, or a path through a symlinked folder.
pub fn read_doc(root: &Path, path: &str) -> Result<Option<String>> {
    let full = checked(root, path)?;
    let meta = match std::fs::symlink_metadata(&full) {
        Ok(meta) => meta,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error).with_context(|| format!("can't read {path}")),
    };
    if !meta.is_file() {
        bail!("{path} isn't a regular file (a symlink or folder); aiwf only syncs plain files");
    }
    if hard_links(&meta) > 1 {
        bail!("{path} has more than one hard link; aiwf only syncs plain files");
    }
    std::fs::read_to_string(&full).map(Some).with_context(|| format!("can't read {path}"))
}

/// Writes `text` to `root/path`, creating its folders. Never writes through a symlink: the file is
/// written beside its target and renamed over it, which replaces a link rather than following it.
pub fn write_doc(root: &Path, path: &str, text: &str) -> Result<()> {
    let full = checked(root, path)?;
    let parent = full.parent().context("a managed path has a folder")?;
    std::fs::create_dir_all(parent).with_context(|| format!("can't create the folder for {path}"))?;
    checked(root, path)?;
    let name = full.file_name().and_then(|name| name.to_str()).unwrap_or("doc");
    let temp = parent.join(format!(".{name}.aiwf-tmp"));
    std::fs::write(&temp, text).with_context(|| format!("can't write {path}"))?;
    std::fs::rename(&temp, &full).with_context(|| format!("can't write {path}"))
}

/// Removes `root/path` if it exists (never following a symlink).
pub fn remove_doc(root: &Path, path: &str) -> Result<()> {
    let full = checked(root, path)?;
    match std::fs::remove_file(&full) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error).with_context(|| format!("can't remove {path}")),
        _ => Ok(()),
    }
}

/// `root/path`, after checking `path` is relative and plain, and that no folder on the way to it
/// (below `root`) is a symlink.
fn checked(root: &Path, path: &str) -> Result<PathBuf> {
    if path.is_empty() || path.starts_with('/') || path.split('/').any(|part| part.is_empty() || part == "." || part == "..") {
        bail!("refusing the path '{path}': it must be relative, without '.' or '..'");
    }
    let mut current = root.to_path_buf();
    let parts: Vec<&str> = path.split('/').collect();
    for part in &parts[..parts.len() - 1] {
        current.push(part);
        if std::fs::symlink_metadata(&current).is_ok_and(|meta| meta.file_type().is_symlink()) {
            bail!("refusing {path}: {} is a symlink", current.strip_prefix(root).unwrap_or(&current).display());
        }
    }
    Ok(root.join(path))
}

#[cfg(unix)]
fn hard_links(meta: &std::fs::Metadata) -> u64 {
    std::os::unix::fs::MetadataExt::nlink(meta)
}

#[cfg(not(unix))]
fn hard_links(_meta: &std::fs::Metadata) -> u64 {
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn managed_paths_are_plain_relative_markdown_under_the_doc_folders() {
        for good in ["ARCHITECTURE.md", "architecture/money.md", "prds/billing/prd.md", "prds/billing/inputs/2026-12-01-BET-3-evidence.md", "specs/BET-3-boost/tickets/01-api.md"] {
            assert!(is_managed_path(good), "{good}");
        }
        for bad in ["../x.md", "prds/../../x.md", "/etc/x.md", "prds/.hidden.md", "notes/x.md", "prds/billing/prd.txt", "prds//x.md", "aiwf.yaml", ".aiwf/state.md"] {
            assert!(!is_managed_path(bad), "{bad}");
        }
    }

    #[test]
    fn collections_follow_the_folder_layout() {
        assert_eq!(collection_of("ARCHITECTURE.md"), Collection::Architecture);
        assert_eq!(collection_of("architecture/money.md"), Collection::Architecture);
        assert_eq!(collection_of("prds/billing/inputs/note.md"), Collection::Prds);
        assert_eq!(collection_of("specs/BET-3-x/spec.md"), Collection::Specs);
        assert_eq!(collection_of("specs/BET-3-x/tickets/01-api.md"), Collection::Tickets);
        assert_eq!(spec_of_ticket("specs/BET-3-x/tickets/01-api.md").as_deref(), Some("specs/BET-3-x/spec.md"));
        assert!(has_status("prds/billing/prd.md") && has_status("specs/BET-3-x/spec.md") && !has_status("specs/BET-3-x/tickets/01-api.md"));
    }

    #[cfg(unix)]
    #[test]
    fn never_reads_or_writes_through_links() {
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("secret"), "key").unwrap();
        std::fs::create_dir_all(dir.path().join("prds/a")).unwrap();
        std::os::unix::fs::symlink(outside.path().join("secret"), dir.path().join("prds/a/prd.md")).unwrap();
        std::os::unix::fs::symlink(outside.path(), dir.path().join("prds/b")).unwrap();
        std::fs::write(dir.path().join("prds/c.md"), "x").unwrap();
        std::fs::hard_link(dir.path().join("prds/c.md"), dir.path().join("prds/d.md")).unwrap();

        assert!(read_doc(dir.path(), "prds/a/prd.md").is_err());
        assert!(read_doc(dir.path(), "prds/c.md").is_err(), "hard-linked");
        assert!(write_doc(dir.path(), "prds/b/prd.md", "pwned").is_err());
        assert!(!outside.path().join("prd.md").exists());

        write_doc(dir.path(), "prds/a/prd.md", "replaced").unwrap();
        assert_eq!(std::fs::read_to_string(outside.path().join("secret")).unwrap(), "key", "the link is replaced, not followed");
        assert_eq!(read_doc(dir.path(), "prds/a/prd.md").unwrap().as_deref(), Some("replaced"));

        let (files, refused) = managed_files(dir.path());
        assert!(files.contains(&"prds/a/prd.md".to_owned()));
        assert!(refused.contains(&"prds/b".to_owned()), "{refused:?}");
    }
}

//! Lexical path helpers. None of them touch the filesystem, so they work on paths that don't exist yet.

use std::path::{Component, Path, PathBuf};

/// Removes `.` and resolves `..` without following symlinks.
pub fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

/// `path` resolved against `base` (an absolute `path` wins), then normalized.
pub fn resolve(base: &Path, path: &Path) -> PathBuf {
    normalize(&base.join(path))
}

/// An absolute, normalized form of `path`, resolved against the current directory.
pub fn absolute(path: &Path) -> PathBuf {
    let cwd = std::env::current_dir().unwrap_or_default();
    resolve(&cwd, path)
}

/// Expands a leading `~` to the home directory, then makes the path absolute.
pub fn expand_home(path: &str) -> PathBuf {
    let home = || std::env::home_dir().unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()));
    match path.strip_prefix('~') {
        Some("") => home(),
        Some(rest) if rest.starts_with('/') => normalize(&home().join(&rest[1..])),
        _ => absolute(Path::new(path)),
    }
}

//! aiwf's own releases: the version this binary is, the newest tagged release on GitHub, and
//! `aiwf update`, which installs it.
//!
//! A release is a `vX.Y.Z` tag on the ai-workflow repo. Finding the newest uses `git ls-remote`
//! over the person's own SSH access, so it needs no API token and works while the repo is private.

use crate::git::{first_line, git};
use crate::schema::UserConfig;
use std::fmt;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Where aiwf is installed from. Personal `remoteRewrites` apply to it, as to project repos.
pub const SOURCE: &str = "ssh://git@github.com/VinukaThejana/ai-workflow.git";

/// How long `aiwf sync` trusts the last check for a newer release.
const CHECK_EVERY: Duration = Duration::from_secs(24 * 60 * 60);

/// A release version, `major.minor.patch`. Ordered, so the newest is the max.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
}

impl Version {
    /// Parses `0.2.0` or `v0.2.0`. Anything else (a pre-release, a missing part) is `None`.
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = text.trim().trim_start_matches('v').split('.').map(|part| part.parse::<u64>().ok());
        let version = Self { major: parts.next()??, minor: parts.next()??, patch: parts.next()?? };
        parts.next().is_none().then_some(version)
    }

    /// This binary's version.
    pub fn current() -> Self {
        Self::parse(env!("CARGO_PKG_VERSION")).expect("Cargo.toml has a plain x.y.z version")
    }
}

impl fmt::Display for Version {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// The URL aiwf is installed and checked from, after this person's rewrites.
pub fn source(user: &UserConfig) -> String {
    user.resolve_remote(SOURCE)
}

/// The newest `vX.Y.Z` tag at `source`, or `None` if it has none yet.
pub fn latest_release(source: &str) -> Result<Option<Version>, String> {
    let listing = git(&["ls-remote", "--tags", "--refs", "--end-of-options", source], None);
    if !listing.ok {
        return Err(first_line(&listing.err).to_owned());
    }
    Ok(listing
        .out
        .lines()
        .filter_map(|line| line.split_once("refs/tags/").map(|(_, tag)| tag))
        .filter_map(Version::parse)
        .max())
}

/// Like [`latest_release`], but asks GitHub at most once a day: the answer is cached in
/// `$XDG_CACHE_HOME/aiwf/latest-release` (or `~/.cache/…`). Failures aren't cached, and return `None`.
pub fn latest_release_cached(source: &str) -> Option<Version> {
    let cache = cache_file();
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    if let Some((checked, version)) = std::fs::read_to_string(&cache).ok().as_deref().and_then(|text| text.split_once(' '))
        && let (Ok(checked), Some(version)) = (checked.parse::<u64>(), Version::parse(version))
        && now.saturating_sub(checked) < CHECK_EVERY.as_secs()
    {
        return Some(version);
    }
    let latest = latest_release(source).ok()??;
    if let Some(parent) = cache.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(&cache, format!("{now} {latest}"));
    Some(latest)
}

fn cache_file() -> PathBuf {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| crate::paths::expand_home("~/.cache"));
    base.join("aiwf").join("latest-release")
}

/// The command that installs `version` from `source`, as a person would type it.
pub fn install_command(source: &str, version: Version) -> String {
    format!("CARGO_NET_GIT_FETCH_WITH_CLI=true cargo install --locked --force --git {source} --tag v{version} aiwf")
}

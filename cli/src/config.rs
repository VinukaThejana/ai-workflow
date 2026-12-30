//! Loading `aiwf.yaml` (shared, per project) and the per-user config (per machine).

use crate::cloud::{CloudSession, adapt_user_config, in_cloud};
use crate::frontmatter::parse_yaml;
use crate::issues::Issue;
use crate::paths::expand_home;
use crate::release::Version;
use crate::schema::{UserConfig, WorkflowConfig};
use std::path::{Path, PathBuf};

/// The config file at the root of every docs repo.
pub const CONFIG_FILE: &str = "aiwf.yaml";

/// The name `aiwf.yaml` had before the docs repo was renamed from "specs repo".
const OLD_CONFIG_FILE: &str = "workflow.yaml";

/// Reads and schema-checks `aiwf.yaml` from the root of a docs repo, including that at most one
/// tracker is on and that a Kan docs store knows its site. A repo still on the old layout gets the exact renames to make instead of a bare
/// "not found".
pub fn load_workflow_config(docs_root: &Path) -> Result<WorkflowConfig, Issue> {
    let text = std::fs::read_to_string(docs_root.join(CONFIG_FILE)).map_err(|_| {
        if docs_root.join(OLD_CONFIG_FILE).is_file() {
            Issue::error(
                CONFIG_FILE,
                "not found, but workflow.yaml is: this repo uses the old layout. Rename workflow.yaml to aiwf.yaml \
                 and its `specs:` key to `docs:`, PLATFORM.md to ARCHITECTURE.md, and platform/ to architecture/",
            )
        } else {
            Issue::error(CONFIG_FILE, "not found at the root of the docs repo")
        }
    })?;
    check_required_version(&text)?;
    let config: WorkflowConfig = parse_yaml(&text).map_err(|message| Issue::error(CONFIG_FILE, message))?;
    match crate::tracker::conflict(&config).or_else(|| crate::docs_store::config_problem(&config)) {
        Some(message) => Err(Issue::error(CONFIG_FILE, message)),
        None => Ok(config),
    }
}

/// Checks `aiwf:` (the oldest aiwf the project works with) before the schema, so a config written
/// for a newer aiwf says "update" instead of failing on fields this build doesn't know.
fn check_required_version(text: &str) -> Result<(), Issue> {
    let Ok(value) = serde_norway::from_str::<serde_norway::Value>(text) else { return Ok(()) };
    let Some(required) = value.get("aiwf") else { return Ok(()) };
    let written = match required {
        serde_norway::Value::String(text) => text.clone(),
        other => serde_norway::to_string(other).unwrap_or_default().trim().to_owned(),
    };
    let Some(required) = Version::parse(&written) else {
        return Err(Issue::error(CONFIG_FILE, format!("aiwf: '{written}' isn't a version like \"0.2.0\"")));
    };
    let current = Version::current();
    if current < required {
        return Err(Issue::error(
            CONFIG_FILE,
            format!("this project needs aiwf {required} or newer, and this is aiwf {current}. Run `aiwf update`"),
        ));
    }
    Ok(())
}

/// Where this person's config lives: `$AIWF_CONFIG`, else `$XDG_CONFIG_HOME/aiwf/config.yaml`,
/// else `~/.config/aiwf/config.yaml`.
pub fn user_config_path() -> PathBuf {
    if let Some(path) = std::env::var_os("AIWF_CONFIG") {
        return PathBuf::from(path);
    }
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| expand_home("~/.config"));
    base.join("aiwf").join("config.yaml")
}

/// Reads this person's config. A missing file means no personal settings, not an error. In a cloud
/// session it's adapted to the VM ([`adapt_user_config`]).
pub fn load_user_config(path: &Path) -> Result<UserConfig, Issue> {
    let label = path.display().to_string();
    let mut user: UserConfig = match std::fs::read_to_string(path) {
        Ok(text) => parse_yaml(&text).map_err(|message| Issue::error(label, message))?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => UserConfig::default(),
        Err(error) => return Err(Issue::error(label, format!("can't be read: {error}"))),
    };
    if in_cloud() {
        adapt_user_config(&mut user, CloudSession::load(path).as_ref());
    }
    Ok(user)
}

/// Absolute workspace path, with a leading `~` expanded. The person's own `workspaces` entry for
/// this project wins over the shared default in `aiwf.yaml`.
pub fn workspace_path(config: &WorkflowConfig, user: &UserConfig) -> PathBuf {
    let chosen = user.workspaces.get(&*config.project).unwrap_or(&config.workspace);
    expand_home(chosen)
}

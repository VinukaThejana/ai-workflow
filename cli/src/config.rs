//! Loading `workflow.yaml` (shared, per project) and the per-user config (per machine).

use crate::frontmatter::parse_yaml;
use crate::issues::Issue;
use crate::paths::expand_home;
use crate::schema::{UserConfig, WorkflowConfig};
use std::path::{Path, PathBuf};

/// The config file at the root of every specs repo.
pub const CONFIG_FILE: &str = "workflow.yaml";

/// Reads and schema-checks `workflow.yaml` from the root of a specs repo.
pub fn load_workflow_config(specs_root: &Path) -> Result<WorkflowConfig, Issue> {
    let text = std::fs::read_to_string(specs_root.join(CONFIG_FILE))
        .map_err(|_| Issue::error(CONFIG_FILE, "not found at the root of the specs repo"))?;
    parse_yaml(&text).map_err(|message| Issue::error(CONFIG_FILE, message))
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

/// Reads this person's config. A missing file means no personal settings, not an error.
pub fn load_user_config(path: &Path) -> Result<UserConfig, Issue> {
    let label = path.display().to_string();
    match std::fs::read_to_string(path) {
        Ok(text) => parse_yaml(&text).map_err(|message| Issue::error(label, message)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(UserConfig::default()),
        Err(error) => Err(Issue::error(label, format!("can't be read: {error}"))),
    }
}

/// Absolute workspace path, with a leading `~` expanded. The person's own `workspaces` entry for
/// this project wins over the shared default in `workflow.yaml`.
pub fn workspace_path(config: &WorkflowConfig, user: &UserConfig) -> PathBuf {
    let chosen = user.workspaces.get(&*config.project).unwrap_or(&config.workspace);
    expand_home(chosen)
}

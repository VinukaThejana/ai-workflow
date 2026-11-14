//! Loading `aiwf.yaml` (shared, per project) and the per-user config (per machine).

use crate::frontmatter::parse_yaml;
use crate::issues::Issue;
use crate::paths::expand_home;
use crate::schema::{UserConfig, WorkflowConfig};
use std::path::{Path, PathBuf};

/// The config file at the root of every docs repo.
pub const CONFIG_FILE: &str = "aiwf.yaml";

/// The name `aiwf.yaml` had before the docs repo was renamed from "specs repo".
const OLD_CONFIG_FILE: &str = "workflow.yaml";

/// Reads and schema-checks `aiwf.yaml` from the root of a docs repo. A repo still on the old
/// layout gets the exact renames to make instead of a bare "not found".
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
/// this project wins over the shared default in `aiwf.yaml`.
pub fn workspace_path(config: &WorkflowConfig, user: &UserConfig) -> PathBuf {
    let chosen = user.workspaces.get(&*config.project).unwrap_or(&config.workspace);
    expand_home(chosen)
}

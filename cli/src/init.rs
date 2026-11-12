//! `aiwf init`: starts a new project's specs repo by writing `workflow.yaml` from the template
//! compiled into this binary, so the template always matches the `aiwf` that validates it.

use anyhow::{Context, bail};
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};

/// `templates/workflow.yaml`, as shipped with this version of `aiwf`.
pub const WORKFLOW_TEMPLATE: &str = include_str!("../../templates/workflow.yaml");

/// Writes the template to `<specs>/workflow.yaml`, creating `specs` if needed, and returns the
/// file's path. Refuses if the file already exists, so a filled-in config is never overwritten.
pub fn write_workflow_template(specs: &Path) -> anyhow::Result<PathBuf> {
    std::fs::create_dir_all(specs).with_context(|| format!("can't create {}", specs.display()))?;
    let path = specs.join(crate::config::CONFIG_FILE);
    let mut file = match OpenOptions::new().write(true).create_new(true).open(&path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            bail!("{} already exists; aiwf init never overwrites it", path.display())
        }
        Err(error) => return Err(error).with_context(|| format!("can't create {}", path.display())),
    };
    file.write_all(WORKFLOW_TEMPLATE.as_bytes()).with_context(|| format!("can't write {}", path.display()))?;
    Ok(path)
}

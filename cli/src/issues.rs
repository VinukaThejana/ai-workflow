//! Problems found in a specs repo.

use std::fmt;

/// Errors fail validation. Warnings pass, but are shown to the reviewer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Error,
    Warning,
}

/// One problem, tied to the file it was found in (relative to the specs repo root).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Issue {
    pub level: Level,
    pub file: String,
    pub message: String,
}

impl Issue {
    /// An issue that fails validation.
    pub fn error(file: impl Into<String>, message: impl Into<String>) -> Self {
        Self { level: Level::Error, file: file.into(), message: message.into() }
    }

    /// An issue that passes validation but must be acknowledged by the reviewer.
    pub fn warning(file: impl Into<String>, message: impl Into<String>) -> Self {
        Self { level: Level::Warning, file: file.into(), message: message.into() }
    }
}

/// Renders as `file: message`, which is what the CLI prints after the level.
impl fmt::Display for Issue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.file, self.message)
    }
}

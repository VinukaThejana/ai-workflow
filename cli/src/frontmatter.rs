//! Splitting markdown files into a YAML header and a body, and parsing YAML with clear errors.

use regex::Regex;
use serde::de::DeserializeOwned;
use std::sync::LazyLock;

static FRONTMATTER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?s)\A\x{FEFF}?---[ \t]*\r?\n(.*?)(?:\r?\n)?---[ \t]*(?:\r?\n|\z)(.*)\z").expect("valid pattern"));

/// Splits a markdown file into `(header, body)`. The header is the YAML between the opening `---` lines.
pub fn split(text: &str) -> Result<(&str, &str), String> {
    let captures = FRONTMATTER
        .captures(text)
        .ok_or("missing YAML header (the file must start with a '---' block)")?;
    let part = |index| captures.get(index).map_or("", |m| m.as_str());
    Ok((part(1), part(2)))
}

/// Deserializes YAML into `T`. Errors name the failing field, e.g. `jira.project: must be …`.
pub fn parse_yaml<T: DeserializeOwned>(text: &str) -> Result<T, String> {
    let deserializer = serde_norway::Deserializer::from_str(text);
    serde_path_to_error::deserialize(deserializer).map_err(|error| {
        let path = error.path().to_string();
        let message = error.into_inner().to_string();
        if path == "." {
            return message;
        }
        // serde_norway prefixes some messages with a (shorter) path of its own; keep only the full one.
        let message = match message.split_once(": ") {
            Some((prefix, rest)) if path.starts_with(prefix) => rest.to_owned(),
            _ => message,
        };
        format!("{path}: {message}")
    })
}

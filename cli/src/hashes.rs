//! Content hashes that pin exactly what a spec or ticket was written from.
//!
//! A spec pins each in-scope requirement's text (`prd.brs: { BR-12: <hash> }`), and a ticket pins
//! its spec (`specHash`). Hashes, unlike commit ids, survive squash and rebase merges, and they
//! change only when the pinned text does: editing one requirement flags exactly the specs that
//! rely on it.

use regex::Regex;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::sync::LazyLock;

static BR_HEADING: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^#{3,4}\s+\**(BR-\d+)\b").expect("valid pattern"));
static SECTION_END: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^#{1,3}\s").expect("valid pattern"));

/// The first 12 hex characters of SHA-256 over `text`, after trimming trailing whitespace on each
/// line and blank lines at either end, so editor whitespace noise never changes a hash.
pub fn content_hash(text: &str) -> String {
    let lines: Vec<&str> = text.lines().map(str::trim_end).collect();
    let start = lines.iter().position(|line| !line.is_empty()).unwrap_or(lines.len());
    let end = lines.iter().rposition(|line| !line.is_empty()).map_or(start, |last| last + 1);
    let digest = Sha256::digest(lines[start..end].join("\n").as_bytes());
    digest.iter().take(6).map(|byte| format!("{byte:02x}")).collect()
}

/// Each requirement's section in a PRD body: from its `### BR-n` heading to the next heading of
/// level 1–3 or the next requirement heading. Headings inside code fences don't count.
pub fn requirement_sections(body: &str) -> BTreeMap<String, String> {
    let mut sections: BTreeMap<String, String> = BTreeMap::new();
    let mut current: Option<String> = None;
    let mut fence: Option<&str> = None;
    for line in body.lines() {
        let trimmed = line.trim_start();
        if let Some(marker) = fence {
            if trimmed.starts_with(marker) {
                fence = None;
            }
        } else if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            fence = Some(&trimmed[..3]);
        } else if let Some(captures) = BR_HEADING.captures(line) {
            current = Some(captures[1].to_owned());
        } else if SECTION_END.is_match(line) {
            current = None;
        }
        if let Some(id) = &current {
            let section = sections.entry(id.clone()).or_default();
            section.push_str(line);
            section.push('\n');
        }
    }
    sections
}

/// Hashes of every requirement in a PRD body, keyed by id.
pub fn requirement_hashes(body: &str) -> BTreeMap<String, String> {
    requirement_sections(body).iter().map(|(id, text)| (id.clone(), content_hash(text))).collect()
}

/// The hash a ticket pins: the spec's whole body, below its header.
pub fn spec_hash(body: &str) -> String {
    content_hash(body)
}

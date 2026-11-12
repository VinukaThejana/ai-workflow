//! Reading the parts of a PRD or spec body that the gates check: requirement ids, scenarios and
//! the requirements they cite, and open questions. Formats are fixed by the templates (see
//! `skills/_reference/documents.md`).
//!
//! Parsing fails safe: anything that looks like an open question counts as one, and a list item
//! under Open questions without a recognisable id is reported as malformed, never skipped.
//! Text inside code fences (``` or ~~~) and HTML comments is ignored, so examples don't count.

use regex::Regex;
use std::sync::LazyLock;

static BR_HEADING: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^#{3,4}\s+\**(BR-\d+)\b").expect("valid pattern"));
static SCENARIO_HEADING: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^#{3,4}\s+\**(S-\d+)\b(.*)$").expect("valid pattern"));
static TRAILING_PARENS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\(([^()]*)\)\s*$").expect("valid pattern"));
static BR_RANGE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"BR-(\d+)\s*(?:[–—-]|\.\.|to)\s*(?:BR-)?(\d+)").expect("valid pattern"));
static BR_ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bBR-(\d+)\b").expect("valid pattern"));
static LIST_ITEM: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*(?:[-*+]|\d+[.)])\s+(?:\[[ xX]\]\s+)?(.*)$").expect("valid pattern"));
static QUESTION_ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bQ-\d+\b").expect("valid pattern"));
static BLOCKS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)blocks:\s*([^)]*)").expect("valid pattern"));

/// A spec scenario and the requirements it says it proves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scenario {
    pub id: String,
    pub brs: Vec<String>,
}

/// One open question. `blocks` lists the requirements it holds up (`blocks: BR-14, BR-15`); an
/// empty list means it holds up the whole document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    pub id: String,
    pub blocks: Vec<String>,
}

/// The `## Open questions` section: questions found, and list items with no recognisable `Q-n` id.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OpenQuestions {
    pub questions: Vec<Question>,
    pub malformed: Vec<String>,
}

impl OpenQuestions {
    /// Whether anything is still open, including items whose format couldn't be read.
    pub fn any(&self) -> bool {
        !self.questions.is_empty() || !self.malformed.is_empty()
    }

    /// Ids of every open question.
    pub fn ids(&self) -> Vec<&str> {
        self.questions.iter().map(|question| question.id.as_str()).collect()
    }

    /// Questions that hold up the whole document, because they name no requirement.
    pub fn unscoped(&self) -> Vec<&str> {
        self.questions.iter().filter(|question| question.blocks.is_empty()).map(|question| question.id.as_str()).collect()
    }
}

/// Body lines outside code fences and HTML comments.
fn prose(body: &str) -> Vec<&str> {
    let mut fence: Option<&str> = None;
    let mut in_comment = false;
    let mut lines = Vec::new();
    for line in body.lines() {
        let trimmed = line.trim_start();
        if let Some(marker) = fence {
            if trimmed.starts_with(marker) {
                fence = None;
            }
            continue;
        }
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            fence = Some(&trimmed[..3]);
            continue;
        }
        if in_comment {
            in_comment = !line.contains("-->");
            continue;
        }
        if trimmed.starts_with("<!--") {
            in_comment = !line.contains("-->");
            continue;
        }
        lines.push(line);
    }
    lines
}

/// Requirement ids from `### BR-n: …` (or `####`, optionally bold) headings, duplicates kept.
pub fn requirement_ids(body: &str) -> Vec<String> {
    prose(body).iter().filter_map(|line| BR_HEADING.captures(line).map(|c| c[1].to_owned())).collect()
}

/// Scenarios from `### S-n: name (BR-a, BR-b)` headings. Cited BRs come only from the trailing
/// parentheses, so a BR named in the scenario's title isn't mistaken for a citation. Ranges such as
/// `BR-1–BR-3` expand to every id in between.
pub fn scenarios(body: &str) -> Vec<Scenario> {
    prose(body)
        .iter()
        .filter_map(|line| {
            let captures = SCENARIO_HEADING.captures(line)?;
            let rest = &captures[2];
            let cited = TRAILING_PARENS.captures(rest).map(|c| c[1].to_owned()).unwrap_or_default();
            Some(Scenario { id: captures[1].to_owned(), brs: cited_brs(&cited) })
        })
        .collect()
}

fn cited_brs(text: &str) -> Vec<String> {
    let mut brs = Vec::new();
    let mut ranged = String::from(text);
    for range in BR_RANGE.captures_iter(text) {
        let (from, to): (u32, u32) = (range[1].parse().unwrap_or(0), range[2].parse().unwrap_or(0));
        if from <= to && to - from <= 100 {
            brs.extend((from..=to).map(|n| format!("BR-{n}")));
        }
        ranged = ranged.replace(&range[0], "");
    }
    brs.extend(BR_ID.captures_iter(&ranged).map(|c| format!("BR-{}", &c[1])));
    let mut seen = std::collections::HashSet::new();
    brs.retain(|br| seen.insert(br.clone()));
    brs
}

/// Everything listed under any `##` heading that contains "open questions" (numbered headings
/// such as `## 8. Open questions` included). Every list item counts as open; an item that is
/// just "None" means the section is empty. `blocks: BR-n, …` in an item scopes it to those requirements.
pub fn open_questions(body: &str) -> OpenQuestions {
    let mut in_section = false;
    let mut found = OpenQuestions::default();
    for line in prose(body) {
        if let Some(heading) = line.strip_prefix("## ") {
            in_section = heading.to_ascii_lowercase().contains("open questions");
            continue;
        }
        if line.starts_with("# ") {
            in_section = false;
            continue;
        }
        if !in_section {
            continue;
        }
        let Some(item) = LIST_ITEM.captures(line) else { continue };
        let text = item[1].trim();
        if text.trim_matches(|c: char| c == '.' || c == '*' || c == '_').eq_ignore_ascii_case("none") {
            continue;
        }
        match QUESTION_ID.find(text) {
            Some(id) => {
                let blocks = BLOCKS.captures(text).map(|c| cited_brs(&c[1])).unwrap_or_default();
                found.questions.push(Question { id: id.as_str().to_owned(), blocks });
            }
            None => found.malformed.push(text.to_owned()),
        }
    }
    found
}

/// Values that appear more than once, each reported once, in first-seen order.
pub fn duplicates<T: Eq + std::hash::Hash + Clone>(values: impl IntoIterator<Item = T>) -> Vec<T> {
    let mut seen = std::collections::HashSet::new();
    let mut repeated: Vec<T> = Vec::new();
    for value in values {
        if !seen.insert(value.clone()) && !repeated.contains(&value) {
            repeated.push(value);
        }
    }
    repeated
}

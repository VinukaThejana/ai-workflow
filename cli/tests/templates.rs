//! The templates the skills copy must produce documents the validator accepts. This builds a
//! specs repo from them the way the skills do (PRD → spec pinned with `aiwf hash` → tickets copying
//! their contract), filling only the placeholders an author must fill, and requires 0 issues.

use aiwf::frontmatter::split;
use aiwf::hashes::{requirement_hashes, spec_hash};
use aiwf::validate::validate_specs_repo;
use std::path::Path;

fn source(path: &str) -> String {
    std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(path)).unwrap()
}

fn write(root: &Path, path: &str, text: &str) {
    let target = root.join(path);
    std::fs::create_dir_all(target.parent().unwrap()).unwrap();
    std::fs::write(target, text).unwrap();
}

/// The section of `body` under the heading that starts with `heading`, up to the next `##`/`###`.
fn section(body: &str, heading: &str) -> String {
    let mut lines = body.lines().skip_while(|line| !line.starts_with(heading)).skip(1);
    lines.by_ref().take_while(|line| !line.starts_with("## ") && !line.starts_with("### ")).collect::<Vec<_>>().join("\n")
}

#[test]
fn documents_built_from_the_templates_pass_validation() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(root, "workflow.yaml", &source("templates/workflow.yaml"));

    // PRD: the author names the area and the requirement, and approves it.
    let prd = source("skills/prd/template.md")
        .replace("<area-slug>", "boosts")
        .replace("<KEY>", "EX-1")
        .replace("<YYYY-MM-DD>", "2026-11-05")
        .replace("status: draft", "status: approved");
    write(root, "prds/boosts/prd.md", &prd);
    let br1 = requirement_hashes(split(&prd).unwrap().1)["BR-1"].clone();

    // Spec: pinned with the hash aiwf hash would print; layer ids from workflow.yaml.
    let spec = source("skills/spec/template.md")
        .replace("<KEY>", "EX-1")
        .replace("<area-slug>", "boosts")
        .replace("BR-<n>: <hash>", &format!("BR-1: {br1}"))
        .replace("BR-<n>", "BR-1")
        .replace("<repo-name>: { branch: <base branch>, commit: <commit from .aiwf/state.json> }", "example-api: { branch: main, commit: abc1234 }")
        .replace("<api-layer-id>", "api")
        .replace("status: draft", "status: approved");
    write(root, "specs/EX-1-boost/spec.md", &spec);
    let spec_body = split(&spec).unwrap().1.to_owned();
    let hash = spec_hash(&spec_body);

    // Tickets: an api ticket copying its contract (as /tickets does), and the qa ticket.
    let ticket = source("skills/tickets/template.md")
        .replace("<layer id from workflow.yaml, or qa>", "api")
        .replace("<repo name>", "example-api")
        .replace("[<layer jiraLabels…>, spec-<KEY>]", "[backend, spec-EX-1]")
        .replace("BR-<n>", "BR-1")
        .replace("S-<n>", "S-1")
        .replace("<from aiwf hash spec <KEY>>", &hash)
        .replace("<The spec's `### <layer id>` contract section, copied in full, exactly as written.>", &section(&spec_body, "### api"));
    write(root, "specs/EX-1-boost/tickets/01-api-boost.md", &ticket);
    let qa = ticket
        .replace("layer: api", "layer: qa")
        .replace("repo: example-api                     # omit for the qa ticket\n", "")
        .replace("blockedBy: []", "blockedBy: [\"01\"]");
    write(root, "specs/EX-1-boost/tickets/02-qa-integration.md", &qa);

    let issues: Vec<String> = validate_specs_repo(root).iter().map(ToString::to_string).collect();
    assert_eq!(issues, Vec::<String>::new());
}

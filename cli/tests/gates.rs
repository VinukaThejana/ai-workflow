//! The approval and coverage gates, on a copy of the `valid` fixture: an approved PRD, an approved
//! spec pinning its requirements by hash, and tickets pinning the spec. Each test changes one
//! thing and checks the gate that catches it. No git is needed: approval is `status: approved` in
//! the tree, and pins are content hashes.

use aiwf::issues::Level;
use aiwf::validate::validate_specs_repo;
use std::path::{Path, PathBuf};

const SPEC: &str = "specs/AC-12-evening-boost/spec.md";
const PRD: &str = "prds/driver-earnings/prd.md";
const TICKETS: [&str; 3] = [
    "specs/AC-12-evening-boost/tickets/01-db-boost-rule.md",
    "specs/AC-12-evening-boost/tickets/02-api-apply-boost.md",
    "specs/AC-12-evening-boost/tickets/03-qa-integration.md",
];

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().flatten() {
        let target = to.join(entry.file_name());
        if entry.path().is_dir() { copy_dir(&entry.path(), &target) } else { std::fs::copy(entry.path(), target).unwrap(); }
    }
}

struct Specs {
    _dir: tempfile::TempDir,
    root: PathBuf,
}

impl Specs {
    fn approved_chain() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("specs");
        copy_dir(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/valid"), &root);
        Self { _dir: dir, root }
    }

    fn edit(&self, file: &str, change: impl Fn(&str) -> String) {
        let path = self.root.join(file);
        let text = std::fs::read_to_string(&path).unwrap();
        let changed = change(&text);
        assert_ne!(text, changed, "edit to {file} changed nothing");
        std::fs::write(&path, changed).unwrap();
    }

    fn issues(&self) -> Vec<(Level, String)> {
        validate_specs_repo(&self.root).into_iter().map(|issue| (issue.level, issue.to_string())).collect()
    }
}

fn has(issues: &[(Level, String)], level: Level, text: &str) -> bool {
    issues.iter().any(|(found, message)| *found == level && message.contains(text))
}

fn errors(issues: &[(Level, String)]) -> Vec<&String> {
    issues.iter().filter(|(level, _)| *level == Level::Error).map(|(_, message)| message).collect()
}

#[test]
fn an_approved_chain_passes_every_gate() {
    assert_eq!(Specs::approved_chain().issues(), vec![]);
}

#[test]
fn an_approved_prd_may_keep_only_questions_scoped_to_requirements() {
    let specs = Specs::approved_chain();
    specs.edit(PRD, |text| text.replace("- None", "- **Q-1** (owner: Finance): which GL?"));
    assert!(has(&specs.issues(), Level::Error, "prd.md: is marked approved but has open question(s) that hold up the whole PRD (Q-1)"));

    // Scoped to BR-2: the PRD is fine, but the spec relying on BR-2 is held up.
    specs.edit(PRD, |text| text.replace("(owner: Finance)", "(owner: Finance, blocks: BR-2)"));
    let issues = specs.issues();
    assert!(!errors(&issues).iter().any(|message| message.starts_with(PRD)), "{issues:#?}");
    assert!(has(&issues, Level::Error, "BR-2 is blocked by open question Q-1"), "{issues:#?}");
}

#[test]
fn an_edited_requirement_is_flagged_on_every_spec_that_pinned_it() {
    let specs = Specs::approved_chain();
    specs.edit(PRD, |text| text.replace("earn a 10% boost", "earn a 15% boost"));
    let issues = specs.issues();
    assert!(has(&issues, Level::Warning, "BR-1 changed in prds/driver-earnings/prd.md since this spec pinned it"), "{issues:#?}");
    assert!(!has(&issues, Level::Warning, "BR-2 changed"), "only the edited requirement is flagged: {issues:#?}");
}

#[test]
fn an_uncovered_requirement_is_an_error_unless_deferred_with_a_reason() {
    let specs = Specs::approved_chain();
    specs.edit(SPEC, |text| text.replace("### S-2: Driver sees the boosted amount (BR-2)\n", ""));
    assert!(has(&specs.issues(), Level::Error, "BR-2 is in scope but no scenario covers it"));

    specs.edit(SPEC, |text| text.replace("repos:", "deferredBrs: [{ id: BR-2, reason: app work next sprint }]\nrepos:"));
    let issues = specs.issues();
    assert!(has(&issues, Level::Warning, "BR-2 is in scope but deferred: app work next sprint"), "{issues:#?}");
    assert!(!errors(&issues).iter().any(|message| message.starts_with(SPEC)), "{issues:#?}");
}

#[test]
fn scenarios_must_cite_requirements_in_scope() {
    let specs = Specs::approved_chain();
    specs.edit(SPEC, |text| text.replace("(BR-2)", "(BR-9)").replace("is boosted (BR-1)", "is boosted"));
    let issues = specs.issues();
    assert!(has(&issues, Level::Error, "scenario S-1 cites no requirement"), "{issues:#?}");
    assert!(has(&issues, Level::Error, "scenario S-2 cites BR-9, which isn't in prd.brs"), "{issues:#?}");
}

#[test]
fn an_approved_spec_needs_its_prd_approved_and_overrides_show_their_reason() {
    let specs = Specs::approved_chain();
    specs.edit(PRD, |text| text.replace("status: approved", "status: draft"));
    assert!(has(&specs.issues(), Level::Error, "is approved, but prds/driver-earnings/prd.md isn't"));

    let specs = Specs::approved_chain();
    specs.edit(SPEC, |text| {
        let line = text.lines().find(|line| line.starts_with("prd:")).unwrap();
        text.replace(line, "prdOverride: hotfix agreed with the PM")
    });
    let issues = specs.issues();
    assert!(has(&issues, Level::Warning, "has no PRD (prdOverride): hotfix agreed with the PM"), "{issues:#?}");
}

#[test]
fn tickets_need_an_approved_spec_and_go_stale_when_it_changes() {
    let specs = Specs::approved_chain();
    specs.edit(SPEC, |text| text.replace("status: approved", "status: draft"));
    assert!(has(&specs.issues(), Level::Error, "tickets need an approved spec"));

    let specs = Specs::approved_chain();
    specs.edit(SPEC, |text| text.replace("D-1** (2026-11-05, PM)", "D-1** (2026-11-06, PM)"));
    assert!(has(&specs.issues(), Level::Warning, "changed since these tickets were written"));
}

#[test]
fn full_size_needs_one_complete_qa_ticket_and_lite_caps_the_ticket_count() {
    let specs = Specs::approved_chain();
    specs.edit(TICKETS[2], |text| text.replace("scenarios: [S-1, S-2]", "scenarios: [S-1]"));
    assert!(has(&specs.issues(), Level::Error, "the qa ticket must cover every scenario; missing S-2"));

    let specs = Specs::approved_chain();
    std::fs::remove_file(specs.root.join(TICKETS[2])).unwrap();
    assert!(has(&specs.issues(), Level::Error, "a full-size spec needs one integration ticket"));
    specs.edit(SPEC, |text| text.replace("status: approved", "status: approved\nsize: lite"));
    // Lite: the QA ticket is optional. (The header edit doesn't change the body, so no staleness.)
    assert!(errors(&specs.issues()).is_empty(), "{:#?}", specs.issues());

    std::fs::copy(specs.root.join(TICKETS[1]), specs.root.join("specs/AC-12-evening-boost/tickets/04-another.md")).unwrap();
    assert!(has(&specs.issues(), Level::Error, "a lite spec allows at most 2 tickets besides qa"));
}

#[test]
fn a_ticket_must_carry_its_layers_contract_verbatim() {
    let specs = Specs::approved_chain();
    specs.edit(TICKETS[0], |text| text.replace("percent numeric(5,2)", "percent float"));
    let issues = specs.issues();
    assert!(has(&issues, Level::Error, "isn't the `### db` section of specs/AC-12-evening-boost/spec.md, copied verbatim"), "{issues:#?}");
}

#[test]
fn ticket_numbers_are_unique_and_tickets_only_target_pinned_repos() {
    let specs = Specs::approved_chain();
    std::fs::copy(specs.root.join(TICKETS[1]), specs.root.join("specs/AC-12-evening-boost/tickets/02-duplicate.md")).unwrap();
    specs.edit(TICKETS[0], |text| text.replace("repo: acme-entities", "repo: acme-driver-app").replace("layer: db", "layer: driver-app"));
    let issues = specs.issues();
    assert!(has(&issues, Level::Error, "more than one ticket is numbered 02"), "{issues:#?}");
    assert!(has(&issues, Level::Error, "targets acme-driver-app, which the spec doesn't pin"), "{issues:#?}");
}

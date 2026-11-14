//! `aiwf init` sets up a docs repo the validator accepts, and re-running it never touches the
//! project's own files; config versions are checked before anything else.

use aiwf::init::{Outcome, init_docs_repo, scaffold, write_user_config};
use aiwf::validate::validate_docs_repo;

fn outcome_of(outcomes: &[(String, Outcome)], path: &str) -> Outcome {
    outcomes.iter().find(|(file, _)| file == path).unwrap_or_else(|| panic!("no outcome for {path}")).1
}

#[test]
fn init_scaffolds_a_docs_repo_that_validates() {
    let dir = tempfile::tempdir().unwrap();
    let docs = dir.path().join("acme/docs");
    let outcomes = init_docs_repo(&docs).unwrap();
    assert!(outcomes.iter().all(|(_, outcome)| *outcome == Outcome::Created), "{outcomes:?}");
    for path in ["aiwf.yaml", "ARCHITECTURE.md", ".github/CODEOWNERS", ".github/workflows/docs-check.yml", "prds/.gitkeep", "specs/.gitkeep", "architecture/.gitkeep"] {
        assert!(docs.join(path).is_file(), "{path} missing");
    }
    let issues: Vec<String> = validate_docs_repo(&docs).iter().map(ToString::to_string).collect();
    assert_eq!(issues, Vec::<String>::new());
    let ci = std::fs::read_to_string(docs.join(".github/workflows/docs-check.yml")).unwrap();
    assert!(!ci.contains("{{aiwf"), "unrendered placeholder in the CI check");
}

#[test]
fn rerunning_keeps_project_files_and_refreshes_only_the_managed_ci_check() {
    let dir = tempfile::tempdir().unwrap();
    let docs = dir.path();
    init_docs_repo(docs).unwrap();
    std::fs::write(docs.join("aiwf.yaml"), "project: mine\n").unwrap();
    let ci = scaffold(".github/workflows/docs-check.yml");
    std::fs::write(docs.join(ci.path), "# Managed by aiwf. An older copy\n").unwrap();

    let outcomes = init_docs_repo(docs).unwrap();
    assert_eq!(outcome_of(&outcomes, "aiwf.yaml"), Outcome::Kept);
    assert_eq!(std::fs::read_to_string(docs.join("aiwf.yaml")).unwrap(), "project: mine\n");
    assert_eq!(outcome_of(&outcomes, "ARCHITECTURE.md"), Outcome::Unchanged);
    assert_eq!(outcome_of(&outcomes, ci.path), Outcome::Updated);
    assert_eq!(std::fs::read_to_string(docs.join(ci.path)).unwrap(), ci.render());

    // A CI file of the project's own (no marker) is never replaced.
    std::fs::write(docs.join(ci.path), "name: our-own-check\n").unwrap();
    assert_eq!(outcome_of(&init_docs_repo(docs).unwrap(), ci.path), Outcome::Kept);
}

#[test]
fn init_user_writes_the_personal_template_once() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("aiwf/config.yaml");
    write_user_config(&path).unwrap();
    assert!(aiwf::config::load_user_config(&path).is_ok());
    let error = write_user_config(&path).unwrap_err();
    assert!(error.to_string().contains("already exists"), "{error}");
}

#[test]
fn a_config_for_a_newer_aiwf_says_to_update_before_anything_else() {
    let root = tempfile::tempdir().unwrap();
    let current = format!("aiwf: \"{}\"", aiwf::release::Version::current());
    let config = aiwf::init::workflow_template().replacen(&current, "aiwf: \"99.0.0\"", 1) + "someFutureField: true\n";
    std::fs::write(root.path().join("aiwf.yaml"), config).unwrap();
    let issue = aiwf::config::load_workflow_config(root.path()).unwrap_err().to_string();
    assert!(issue.contains("needs aiwf 99.0.0 or newer") && issue.contains("Run `aiwf update`"), "{issue}");
}

#[test]
fn a_repo_on_the_old_layout_is_told_what_to_rename() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("workflow.yaml"), "project: acme\n").unwrap();
    let issue = aiwf::config::load_workflow_config(root.path()).unwrap_err().to_string();
    assert!(issue.contains("Rename workflow.yaml to aiwf.yaml"), "{issue}");
}

#[test]
fn an_architecture_map_missing_a_section_the_skills_need_warns() {
    let dir = tempfile::tempdir().unwrap();
    init_docs_repo(dir.path()).unwrap();
    let map = std::fs::read_to_string(dir.path().join("ARCHITECTURE.md")).unwrap();
    std::fs::write(dir.path().join("ARCHITECTURE.md"), map.replace("## Money", "## Payments")).unwrap();
    let issues: Vec<String> = validate_docs_repo(dir.path()).iter().map(ToString::to_string).collect();
    assert_eq!(issues.len(), 1, "{issues:#?}");
    assert!(issues[0].contains("has no `## Money` section"), "{issues:#?}");
}

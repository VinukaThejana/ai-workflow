//! `aiwf init` writes a config the validator accepts, and never overwrites one.

use aiwf::init::write_workflow_template;
use aiwf::validate::validate_docs_repo;

#[test]
fn init_writes_a_valid_config_into_a_new_folder() {
    let dir = tempfile::tempdir().unwrap();
    let docs = dir.path().join("acme/docs");
    let path = write_workflow_template(&docs).unwrap();
    assert_eq!(path, docs.join("aiwf.yaml"));
    let issues: Vec<String> = validate_docs_repo(&docs).iter().map(ToString::to_string).collect();
    assert_eq!(issues, Vec::<String>::new());
}

#[test]
fn init_refuses_to_overwrite_a_config() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("aiwf.yaml"), "project: mine\n").unwrap();
    let error = write_workflow_template(dir.path()).unwrap_err();
    assert!(error.to_string().contains("already exists"), "{error}");
    assert_eq!(std::fs::read_to_string(dir.path().join("aiwf.yaml")).unwrap(), "project: mine\n");
}

#[test]
fn a_repo_on_the_old_layout_is_told_what_to_rename() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("workflow.yaml"), "project: acme\n").unwrap();
    let issue = aiwf::config::load_workflow_config(root.path()).unwrap_err().to_string();
    assert!(issue.contains("Rename workflow.yaml to aiwf.yaml"), "{issue}");
}

//! `aiwf init` writes a config the validator accepts, and never overwrites one.

use aiwf::init::write_workflow_template;
use aiwf::validate::validate_specs_repo;

#[test]
fn init_writes_a_valid_config_into_a_new_folder() {
    let dir = tempfile::tempdir().unwrap();
    let specs = dir.path().join("acme/specs");
    let path = write_workflow_template(&specs).unwrap();
    assert_eq!(path, specs.join("workflow.yaml"));
    let issues: Vec<String> = validate_specs_repo(&specs).iter().map(ToString::to_string).collect();
    assert_eq!(issues, Vec::<String>::new());
}

#[test]
fn init_refuses_to_overwrite_a_config() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("workflow.yaml"), "project: mine\n").unwrap();
    let error = write_workflow_template(dir.path()).unwrap_err();
    assert!(error.to_string().contains("already exists"), "{error}");
    assert_eq!(std::fs::read_to_string(dir.path().join("workflow.yaml")).unwrap(), "project: mine\n");
}

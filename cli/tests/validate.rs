use aiwf::validate::validate_specs_repo;
use std::path::{Path, PathBuf};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name)
}

fn template() -> String {
    std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../templates/workflow.yaml")).unwrap()
}

/// A specs repo containing only `workflow.yaml`.
fn repo_with_config(yaml: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("workflow.yaml"), yaml).unwrap();
    dir
}

fn render(root: &Path) -> Vec<String> {
    validate_specs_repo(root).iter().map(ToString::to_string).collect()
}

#[test]
fn a_consistent_specs_repo_has_no_issues() {
    assert_eq!(render(&fixture("valid")), Vec::<String>::new());
}

#[test]
fn the_starter_template_is_a_valid_config() {
    let repo = repo_with_config(&template());
    assert_eq!(render(repo.path()), Vec::<String>::new());
}

#[test]
fn reports_every_broken_document_with_a_clear_reason() {
    let issues = render(&fixture("broken"));
    let tickets = "specs/AC-14-no-prd/tickets";

    for expected in [
        "prds/driver-earnings/prd.md: area 'driver-payouts' must match its folder name 'driver-earnings'".to_owned(),
        "specs/AC-14-no-prd/spec.md: must cite a PRD (prd) or explain why it has none (prdOverride)".to_owned(),
        "specs/AC-14-no-prd/spec.md: repos lists 'acme-web', which isn't in workflow.yaml".to_owned(),
        "specs/AC-13-bad-key/tickets/01-orphan.md: has no valid spec at specs/AC-13-bad-key/spec.md".to_owned(),
        format!("{tickets}/01-api.md: layer 'apii' isn't declared (declared: api, db, driver-app, qa)"),
        format!("{tickets}/02-driver.md: repo 'acme-api' isn't allowed for layer 'driver-app' (allowed: acme-driver-app)"),
        format!("{tickets}/04-no-header.md: missing YAML header (the file must start with a '---' block)"),
    ] {
        assert!(issues.contains(&expected), "missing: {expected}\ngot: {issues:#?}");
    }

    // Schema errors name the file and the field.
    let starts = |prefix: &str| issues.iter().any(|line| line.starts_with(prefix));
    assert!(starts("specs/AC-13-bad-key/spec.md: key: must be a Jira key like 'PROJ-123' (was \"ac-13\")"), "{issues:#?}");
    assert!(starts(&format!("{tickets}/03-qa.md: type: unknown variant `story`")), "{issues:#?}");
}

#[test]
fn rejects_unknown_fields_so_typos_are_caught() {
    let repo = repo_with_config(&template().replacen("baseBranch: main", "basebranch: main", 1));
    let issues = render(repo.path());
    assert_eq!(issues.len(), 1, "{issues:#?}");
    assert!(issues[0].starts_with("workflow.yaml: specs.basebranch: unknown field `basebranch`"), "{issues:#?}");
}

#[test]
fn catches_layers_that_point_at_undeclared_repos() {
    let repo = repo_with_config(&template().replace("repos: [example-mobile]", "repos: [example-web]"));
    assert_eq!(render(repo.path()), ["workflow.yaml: layer 'mobile' lists repo 'example-web', which isn't in repos"]);
}

#[test]
fn requires_the_specs_repo_base_branch() {
    let repo = repo_with_config(&template().replace("specs:\n  baseBranch: main\n", ""));
    let issues = render(repo.path());
    assert!(issues.iter().any(|line| line.contains("missing field `specs`")), "{issues:#?}");
}

#[test]
fn a_spec_must_pin_branch_and_commit_for_each_repo() {
    let dir = tempfile::tempdir().unwrap();
    let copy = |from: &str| {
        let target = dir.path().join(from);
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::copy(fixture("valid").join(from), target).unwrap();
    };
    copy("workflow.yaml");
    copy("prds/driver-earnings/prd.md");
    let spec = dir.path().join("specs/AC-12-evening-boost/spec.md");
    std::fs::create_dir_all(spec.parent().unwrap()).unwrap();
    let original = std::fs::read_to_string(fixture("valid").join("specs/AC-12-evening-boost/spec.md")).unwrap();
    std::fs::write(&spec, original.replace("{ branch: main, commit: abc1234 }", "abc1234")).unwrap();

    let issues = render(dir.path());
    assert!(issues.iter().any(|line| line.starts_with("specs/AC-12-evening-boost/spec.md: repos.acme-api")), "{issues:#?}");
}

#[test]
fn branch_names_and_remotes_that_git_would_read_as_options_are_rejected() {
    let injected = template().replacen("baseBranch: main", "baseBranch: \"--upload-pack=touch /tmp/x\"", 1);
    assert!(render(repo_with_config(&injected).path()).iter().any(|line| line.contains("must be a branch name")));

    let remote = template().replace("remote: git@github.com:example-org/example-api.git", "remote: \"-uhack\"");
    assert!(render(repo_with_config(&remote).path()).iter().any(|line| line.contains("must be a git remote")));
}

#[test]
fn front_matter_tolerates_a_bom_and_trailing_spaces() {
    let (header, body) = aiwf::frontmatter::split("\u{feff}--- \nkey: AC-1\n---  \n# Body\n").unwrap();
    assert_eq!((header, body), ("key: AC-1", "# Body\n"));
    assert_eq!(aiwf::frontmatter::split("---\n---\nbody").unwrap(), ("", "body"));
}

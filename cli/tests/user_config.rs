use aiwf::config::{load_user_config, workspace_path};
use aiwf::schema::UserConfig;

fn user(yaml: &str) -> UserConfig {
    serde_norway::from_str(yaml).unwrap()
}

#[test]
fn rewrites_by_the_longest_matching_prefix() {
    let config = user(
        r#"remoteRewrites:
  - { from: "git@github.com:", to: "https://github.com/" }
  - { from: "git@github.com:Edine-Services/", to: "git@github.com-pandyt:Edine-Services/" }
"#,
    );
    assert_eq!(
        config.resolve_remote("git@github.com:Edine-Services/ting-api.git"),
        "git@github.com-pandyt:Edine-Services/ting-api.git"
    );
    assert_eq!(config.resolve_remote("git@github.com:other/repo.git"), "https://github.com/other/repo.git");
    assert_eq!(config.resolve_remote("https://gitlab.com/x/y.git"), "https://gitlab.com/x/y.git");
}

#[test]
fn a_personal_workspace_location_overrides_the_shared_default() {
    let shared: aiwf::schema::WorkflowConfig = serde_norway::from_str(
        r#"project: acme
workspace: /shared/acme
specs: { baseBranch: main }
repos: [{ name: acme-api, remote: r, baseBranch: main, language: go }]
layers: [{ id: api, name: API, repos: [acme-api], contract: c, surface: s }]
jira: { site: s, project: AC, intakeProjects: [AC], issueTypes: { epic: E, task: T, bug: B }, links: { blocks: B, defect: D }, clarificationStatus: C }
"#,
    )
    .unwrap();
    assert_eq!(workspace_path(&shared, &UserConfig::default()), std::path::Path::new("/shared/acme"));

    let mine = user("workspaces:\n  acme: /mine/acme-ws\n  other: /mine/other\n");
    assert_eq!(workspace_path(&shared, &mine), std::path::Path::new("/mine/acme-ws"));
}

#[test]
fn a_missing_user_config_means_no_rewrites() {
    let dir = tempfile::tempdir().unwrap();
    let config = load_user_config(&dir.path().join("config.yaml")).unwrap();
    assert!(config.remote_rewrites.is_empty());
}

#[test]
fn a_typo_in_the_user_config_is_an_error_naming_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.yaml");
    std::fs::write(&path, "remoteRewrite: []\n").unwrap();
    let issue = load_user_config(&path).unwrap_err();
    assert_eq!(issue.file, path.display().to_string());
    assert!(issue.message.contains("unknown field `remoteRewrite`"), "{}", issue.message);
}

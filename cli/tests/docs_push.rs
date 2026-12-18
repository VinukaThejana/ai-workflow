use aiwf::docs_push::push_docs;
use aiwf::guard::GuardPolicy;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

fn git(cwd: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(args)
        .current_dir(cwd)
        .env("GIT_AUTHOR_NAME", "test")
        .env("GIT_AUTHOR_EMAIL", "test@example.com")
        .env("GIT_COMMITTER_NAME", "test")
        .env("GIT_COMMITTER_EMAIL", "test@example.com")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(output.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

/// A docs clone with one commit on `main`, of a local bare repo standing in for GitHub.
fn docs_clone(root: &Path) -> (GuardPolicy, PathBuf) {
    let remote = root.join("docs.git");
    let docs = root.join("docs");
    git(root, &["init", "--quiet", "--bare", "--initial-branch=main", &remote.display().to_string()]);
    git(root, &["clone", "--quiet", &remote.display().to_string(), &docs.display().to_string()]);
    git(&docs, &["switch", "--quiet", "-c", "main"]);
    git(&docs, &["commit", "--quiet", "--allow-empty", "-m", "init"]);
    git(&docs, &["push", "--quiet", "origin", "main"]);
    let policy = GuardPolicy {
        workspace: root.join("ws"),
        code_repos: Vec::new(),
        docs,
        docs_base_branch: "main".into(),
        docs_store: aiwf::schema::DocsStoreKind::Git,
        deny: Vec::new(),
    };
    (policy, remote)
}

#[test]
fn pushes_a_new_branch_without_running_hooks() {
    let root = tempfile::tempdir().unwrap();
    let (policy, remote) = docs_clone(root.path());
    let marker = root.path().join("hook-ran");
    let hook = policy.docs.join(".git/hooks/pre-push");
    std::fs::write(&hook, format!("#!/bin/sh\ntouch {}\n", marker.display())).unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();

    git(&policy.docs, &["switch", "--quiet", "-c", "AC-12-evening-boost"]);
    git(&policy.docs, &["commit", "--quiet", "--allow-empty", "-m", "Spec AC-12"]);
    push_docs(&policy).unwrap();

    assert_eq!(git(&remote, &["rev-parse", "AC-12-evening-boost"]), git(&policy.docs, &["rev-parse", "HEAD"]));
    assert_eq!(git(&policy.docs, &["rev-parse", "--abbrev-ref", "@{upstream}"]), "origin/AC-12-evening-boost");
    assert!(!marker.exists(), "the docs repo's pre-push hook must not run");
}

#[test]
fn refuses_the_base_branch_and_a_detached_head() {
    let root = tempfile::tempdir().unwrap();
    let (policy, _) = docs_clone(root.path());
    git(&policy.docs, &["commit", "--quiet", "--allow-empty", "-m", "straight to main"]);
    let error = push_docs(&policy).unwrap_err().to_string();
    assert!(error.contains("base branch"), "{error}");

    git(&policy.docs, &["switch", "--quiet", "--detach"]);
    let error = push_docs(&policy).unwrap_err().to_string();
    assert!(error.contains("isn't on a branch"), "{error}");
}

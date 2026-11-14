use aiwf::guard::{GuardPolicy, check_command};
use std::path::{Path, PathBuf};

const WS: &str = "/ws/acme";

fn policy() -> GuardPolicy {
    GuardPolicy {
        workspace: PathBuf::from(WS),
        code_repos: vec![PathBuf::from(format!("{WS}/acme-api")), PathBuf::from(format!("{WS}/acme-entities"))],
        deny: vec!["**/.env*".into(), "**/*.dump".into(), "**/*.sql".into()],
    }
}

fn check(command: &str, cwd: &str) -> Option<String> {
    check_command(command, Path::new(cwd), &policy())
}

#[test]
fn allows_read_only_commands_and_writes_outside_code_repos() {
    for command in [
        "git status",
        "git -C acme-api log --oneline -20",
        "git diff HEAD~1 -- src/",
        "git branch -a",
        "git -C acme-api branch -r --contains 3f2c1ab",
        "git branch -r --list 'origin/release*'",
        "git -C acme-api grep -n releaseHold origin/uat",
        "git -C acme-api show origin/uat:src/orders.ts",
        "git log --all -S releaseHold --oneline",
        "git for-each-ref --sort=-committerdate refs/remotes/origin",
        "git merge-base origin/development origin/uat",
        "git remote -v",
        "git config --get remote.origin.url",
        "cat acme-api/README.md | head -50",
        "codegraph explore 'driver earnings'",
        "rm /specs/specs/AC-1-x/tickets/09-draft.md",
        "cp acme-api/src/types.ts /specs/notes/types.ts",
    ] {
        assert_eq!(check(command, WS), None, "should allow: {command}");
    }
}

#[test]
fn blocks_git_writes_secret_paths_and_changes_to_code_repos() {
    let api = format!("{WS}/acme-api");
    for (command, cwd, reason) in [
        ("git commit -m wip", WS, "git commit is blocked"),
        ("git -C acme-api checkout main", WS, "git checkout is blocked"),
        ("git status && git push origin main", WS, "git push is blocked"),
        ("git branch -D old", WS, "git branch is blocked"),
        ("git branch new-feature", WS, "git branch is blocked"),
        ("git branch --contains HEAD -D old", WS, "git branch is blocked"),
        ("git fetch origin", WS, "git fetch is blocked"),
        ("git remote set-url origin x", WS, "git remote is blocked"),
        ("git config user.name bot", WS, "git config is blocked"),
        ("cat acme-api/.env", WS, "matches a protected path"),
        ("FOO=1 head -5 .env.local", WS, "matches a protected path"),
        ("psql < backup.sql", WS, "matches a protected path"),
        ("rm -rf acme-api/src", WS, "inside the read-only repo acme-api"),
        ("mv src/a.ts src/b.ts", api.as_str(), "inside the read-only repo acme-api"),
        ("echo $(touch ../acme-entities/x)", api.as_str(), "inside the read-only repo acme-entities"),
    ] {
        let refused = check(command, cwd).unwrap_or_else(|| panic!("should block: {command}"));
        assert!(refused.contains(reason), "{command}: {refused}");
    }
}

#[test]
fn a_repo_name_prefix_is_not_the_repo() {
    // `acme-api-docs` starts with `acme-api` as a string, but it's a different folder.
    assert_eq!(check("rm -rf acme-api-docs/old", WS), None);
}

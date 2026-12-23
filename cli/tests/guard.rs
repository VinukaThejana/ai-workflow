use aiwf::guard::{GuardPolicy, Verdict, check_command, check_read_path, evaluate_hook_json, judge};
use std::path::{Path, PathBuf};

const WS: &str = "/ws/acme";

fn policy() -> GuardPolicy {
    GuardPolicy {
        workspace: PathBuf::from(WS),
        code_repos: vec![PathBuf::from(format!("{WS}/acme-api")), PathBuf::from(format!("{WS}/acme-entities"))],
        docs: PathBuf::from("/docs"),
        docs_base_branch: "main".into(),
        docs_store: aiwf::schema::DocsStoreKind::Git,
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
        "rm /docs/specs/AC-1-x/tickets/09-draft.md",
        "cp acme-api/src/types.ts /docs/notes/types.ts",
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
fn deny_patterns_match_the_whole_path_not_just_the_file_name() {
    let policy = GuardPolicy {
        deny: vec!["acme-api/secrets/**".into(), "acme-api/keys/*.json".into(), "*.pem".into()],
        ..policy()
    };
    let api = format!("{WS}/acme-api");
    let secrets = format!("{WS}/acme-api/secrets");
    let blocked = |command: &str, cwd: &str| check_command(command, Path::new(cwd), &policy).is_some();

    for (command, cwd) in [
        ("cat acme-api/secrets/prod/token", WS),
        ("cat secrets/token", api.as_str()),
        ("cat ../acme-api/keys/a.json", api.as_str()),
        ("cat /ws/acme/acme-api/keys/a.json", "/docs"),
        ("cat token", secrets.as_str()),
        // A pattern without a folder matches at any depth.
        ("cat acme-api/certs/server.pem", WS),
    ] {
        assert!(blocked(command, cwd), "should block: {command} in {cwd}");
    }
    for (command, cwd) in [
        ("ls acme-api", WS),
        ("cat acme-api/package.json", WS),
        ("cat acme-entities/secrets/readme.md", WS),
        // The program and its flags aren't files in the denied folder.
        ("ls -la", secrets.as_str()),
    ] {
        assert!(!blocked(command, cwd), "should allow: {command} in {cwd}");
    }

    // File tools resolve a relative path from the agent's cwd, not the hook process's.
    let read = |path: &str| check_read_path(path, Path::new(&api), &policy).is_some();
    assert!(read("secrets/token"));
    assert!(!read("package.json"));
}

#[test]
fn deny_exceptions_reopen_files_and_the_last_match_wins() {
    let policy = GuardPolicy {
        deny: ["**/.env*", "!**/.env.example", "acme-api/secrets/", "!acme-api/secrets/README.md", "acme-entities/.env.example"]
            .map(String::from)
            .to_vec(),
        ..policy()
    };
    let blocked = |path: &str| check_read_path(path, Path::new(WS), &policy).is_some();

    for path in ["acme-api/.env", "acme-api/secrets/prod/token", "acme-entities/.env.example"] {
        assert!(blocked(path), "should block {path}");
    }
    for path in ["acme-api/.env.example", "acme-api/secrets/README.md"] {
        assert!(!blocked(path), "should allow {path}");
    }
}

#[test]
fn a_repo_name_prefix_is_not_the_repo() {
    // `acme-api-docs` starts with `acme-api` as a string, but it's a different folder.
    assert_eq!(check("rm -rf acme-api-docs/old", WS), None);
}

#[test]
fn the_docs_repo_allows_branching_staging_committing_merging_stashing_and_safe_branch_delete() {
    for (command, cwd) in [
        ("git switch -c AC-12-evening-boost", "/docs"),
        ("git -C /docs switch -c AC-12-evening-boost --no-track origin/main", WS),
        ("git -C /docs switch AC-12-evening-boost", WS),
        ("git branch AC-13-refunds", "/docs/specs"),
        ("git branch -d AC-10-old", "/docs"),
        ("git branch --delete AC-10-old", "/docs"),
        ("git add specs/AC-12-evening-boost", "/docs"),
        ("git -C ../docs commit -m 'Spec AC-12'", "/"),
        ("git -c core.quotePath=false commit -m x", "/docs"),
        ("git -C /docs merge --no-edit origin/main", WS),
        ("git -C /docs merge --abort", WS),
        ("git -C /docs stash", WS),
        ("git -C /docs stash push -u -m 'wip: AC-12'", WS),
        ("git -C /docs stash pop", WS),
        ("git -C /docs stash list", WS),
    ] {
        assert_eq!(check(command, cwd), None, "should allow: {command} in {cwd}");
    }
}

#[test]
fn the_docs_repo_refuses_pushes_discarded_work_and_redirected_git() {
    for (command, cwd, reason) in [
        ("git push origin AC-12", "/docs", "aiwf docs push /ws/acme/.aiwf/guard.json"),
        ("git fetch origin", "/docs", "aiwf docs fetch /ws/acme/.aiwf/guard.json"),
        ("git pull", "/docs", "aiwf docs pull /ws/acme/.aiwf/guard.json"),
        ("git switch -C main", "/docs", "git switch is blocked"),
        ("git switch -Cf main", "/docs", "git switch is blocked"),
        ("git switch --discard-changes main", "/docs", "git switch is blocked"),
        ("git branch -D AC-12", "/docs", "git branch is blocked"),
        ("git branch -df AC-12", "/docs", "git branch is blocked"),
        ("git branch --delete --force AC-12", "/docs", "git branch is blocked"),
        ("git stash drop", "/docs", "git stash is blocked"),
        ("git stash clear", "/docs", "git stash is blocked"),
        ("git reset HEAD~1", "/docs", "git reset is blocked"),
        // The same commands aimed at a code repo stay read-only.
        ("git -C /ws/acme/acme-api commit -m x", "/docs", "read-only in this workspace"),
        ("git -C /ws/acme/acme-api merge origin/main", "/docs", "read-only in this workspace"),
        ("git -C /ws/acme/acme-api stash", "/docs", "read-only in this workspace"),
        ("git -C /ws/acme/acme-api branch -d old", "/docs", "read-only in this workspace"),
        ("git --git-dir=/ws/acme/acme-api/.git commit -m x", "/docs", "read-only in this workspace"),
        ("git --work-tree /ws/acme/acme-api add .", "/docs", "read-only in this workspace"),
    ] {
        let refused = check(command, cwd).unwrap_or_else(|| panic!("should block: {command}"));
        assert!(refused.contains(reason), "{command}: {refused}");
    }
}

fn verdict(command: &str, cwd: &str) -> Verdict {
    judge(command, Path::new(cwd), &policy())
}

#[test]
fn approves_the_workflows_own_commands() {
    for (command, cwd) in [
        (r#"aiwf hash --docs "/docs" spec AC-12"#, WS),
        ("aiwf validate /docs", WS),
        (r#"aiwf citations --docs "/docs" "/docs/ARCHITECTURE.md""#, WS),
        (r#"aiwf jira --docs "/docs" show AC-12"#, WS),
        (r#"aiwf issue --docs "/docs" show u53izm228xhr"#, WS),
        (r#"aiwf issue --docs "/docs" list --status "In Progress""#, WS),
        ("aiwf issue list", WS),
        ("aiwf jira --docs /docs list", WS),
        ("aiwf docs sync /ws/acme/.aiwf/guard.json", WS),
        ("aiwf docs fetch /ws/acme/.aiwf/guard.json", WS),
        ("aiwf docs pull /ws/acme/.aiwf/guard.json", WS),
        ("aiwf docs push /ws/acme/.aiwf/guard.json", WS),
        ("aiwf docs pr /ws/acme/.aiwf/guard.json", WS),
        ("aiwf docs pr-view /ws/acme/.aiwf/guard.json", WS),
        (r#"codegraph explore -p acme-api "driver earnings""#, WS),
        ("git -C acme-api show origin/uat:src/orders.ts", WS),
        (r#"git log -1 --format="%h %cs %s" origin/uat"#, WS),
        (r#"git -C "/docs" switch -c AC-12-evening-boost --no-track origin/main"#, WS),
        (r#"git -C "/docs" merge --no-edit origin/main"#, WS),
        (r#"git -C "/docs" stash push -u -m "wip: AC-12""#, WS),
        (r#"git -C "/docs" branch -d AC-10-old"#, WS),
        (r#"git -C "/docs" add specs/AC-12 && git -C "/docs" commit -m "Spec AC-12 (lite); it's ready""#, WS),
    ] {
        assert_eq!(verdict(command, cwd), Verdict::Approve, "should approve: {command}");
    }
}

#[test]
fn leaves_everything_else_to_the_permission_prompt() {
    for command in [
        // Tracker writes are seen by the client, whatever the backend.
        "aiwf jira --docs /docs comment AC-12 --file note.md",
        "aiwf jira --docs /docs transition AC-12 CLARIFICATION",
        "aiwf issue --docs /docs comment u53izm228xhr --file note.md",
        "aiwf issue --docs /docs transition GH-4 needs-info",
        r#"aiwf issue --docs /docs create --summary "Boost" --file t.md --label backend"#,
        "aiwf issue --docs /docs show AC-12 && aiwf issue --docs /docs comment AC-12 --file x.md",
        "aiwf issue",
        "aiwf docs push /tmp/other-policy.json",
        "aiwf docs pr /tmp/other-policy.json",
        "aiwf docs unknown /ws/acme/.aiwf/guard.json",
        // Adding or creating a repo always prompts the engineer to confirm the exact repo.
        "aiwf repo add --docs /docs Edine-Services/ting-payments --language typescript",
        "aiwf repo create --docs /docs Edine-Services/ting-payments --language typescript",
        "codegraph init",
        "cat README.md",
        // Ways to run or write something else from an approved-looking command.
        "git -c core.pager=sh log",
        "GIT_EXTERNAL_DIFF=sh git diff",
        "git log --output=/tmp/x",
        "git grep -Ovim TODO",
        "git log --out\"put=/tmp/x\"",
        "git log > /tmp/x",
        "git log | head",
        "git log; git status",
        "git show $(whoami)",
        r#"git -C /docs commit -m "$(rm -rf ~)""#,
        "git log & git status",
        r#"git log "unterminated"#,
    ] {
        assert_eq!(verdict(command, WS), Verdict::Defer, "should defer: {command}");
    }
}

#[test]
fn a_refusal_wins_over_approval() {
    assert!(matches!(verdict("git -C /docs push origin AC-12", WS), Verdict::Block(_)));
    assert!(matches!(verdict("git -C acme-api commit -m x", WS), Verdict::Block(_)));
}

#[test]
fn guard_speaks_claude_gemini_cli_and_antigravity_hook_protocols() {
    let pol = policy();
    let ws = Path::new(WS);

    // Claude Code: PreToolUse on Bash.
    let claude_ok = evaluate_hook_json(
        r#"{"tool_name":"Bash","tool_input":{"command":"aiwf docs fetch /ws/acme/.aiwf/guard.json"},"cwd":"/ws/acme"}"#,
        &pol,
        ws,
    );
    assert_eq!(claude_ok.exit_code, 0);
    assert!(claude_ok.stdout.as_deref().unwrap_or_default().contains("\"permissionDecision\":\"allow\""));

    let claude_block = evaluate_hook_json(
        r#"{"tool_name":"Bash","tool_input":{"command":"git -C acme-api commit -m x"},"cwd":"/ws/acme"}"#,
        &pol,
        ws,
    );
    assert_eq!(claude_block.exit_code, 2);
    assert!(claude_block.stderr.as_deref().unwrap_or_default().contains("read-only"));

    // Gemini CLI: BeforeTool on shell + read/write tools.
    let gemini_allow = evaluate_hook_json(
        r#"{"hook_event_name":"BeforeTool","tool_name":"run_shell_command","tool_input":{"command":"aiwf docs pr /ws/acme/.aiwf/guard.json"},"cwd":"/ws/acme"}"#,
        &pol,
        ws,
    );
    assert_eq!((gemini_allow.exit_code, gemini_allow.stdout.as_deref()), (0, Some(r#"{"decision":"allow"}"#)));

    let gemini_defer = evaluate_hook_json(
        r#"{"hook_event_name":"BeforeTool","tool_name":"run_shell_command","tool_input":{"command":"aiwf repo create --docs /docs org/svc"},"cwd":"/ws/acme"}"#,
        &pol,
        ws,
    );
    assert_eq!((gemini_defer.exit_code, gemini_defer.stdout.as_deref()), (0, Some("{}")));

    let gemini_block_write = evaluate_hook_json(
        r#"{"hook_event_name":"BeforeTool","tool_name":"write_file","tool_input":{"file_path":"acme-api/src/index.ts"},"cwd":"/ws/acme"}"#,
        &pol,
        ws,
    );
    assert_eq!(gemini_block_write.exit_code, 0);
    assert!(gemini_block_write.stdout.as_deref().unwrap_or_default().contains("\"decision\":\"deny\""));

    let gemini_allow_docs = evaluate_hook_json(
        r#"{"hook_event_name":"BeforeTool","tool_name":"write_file","tool_input":{"file_path":"/docs/prds/billing/prd.md"},"cwd":"/ws/acme"}"#,
        &pol,
        ws,
    );
    assert_eq!((gemini_allow_docs.exit_code, gemini_allow_docs.stdout.as_deref()), (0, Some(r#"{"decision":"allow"}"#)));

    let gemini_block_secret = evaluate_hook_json(
        r#"{"hook_event_name":"BeforeTool","tool_name":"read_file","tool_input":{"file_path":"acme-api/.env.local"},"cwd":"/ws/acme"}"#,
        &pol,
        ws,
    );
    assert!(gemini_block_secret.stdout.as_deref().unwrap_or_default().contains("\"decision\":\"deny\""));

    // Antigravity: camelCase PreToolUse on run_command, write_file/edit_file, read_file.
    let agy_allow = evaluate_hook_json(
        r#"{"hookEventName":"PreToolUse","cwd":"/ws/acme","toolCall":{"name":"run_command","args":{"CommandLine":"aiwf docs sync /ws/acme/.aiwf/guard.json"}}}"#,
        &pol,
        ws,
    );
    assert_eq!(agy_allow.exit_code, 0);
    assert!(agy_allow.stdout.as_deref().unwrap_or_default().contains("\"decision\":\"allow\""));

    let agy_ask = evaluate_hook_json(
        r#"{"hookEventName":"PreToolUse","cwd":"/ws/acme","toolCall":{"name":"run_command","args":{"CommandLine":"aiwf repo add --docs /docs org/svc"}}}"#,
        &pol,
        ws,
    );
    assert_eq!((agy_ask.exit_code, agy_ask.stdout.as_deref()), (0, Some(r#"{"decision":"ask"}"#)));

    let agy_block_config = evaluate_hook_json(
        r#"{"hookEventName":"PreToolUse","cwd":"/ws/acme","toolCall":{"name":"edit_file","args":{"Path":"/docs/aiwf.yaml"}}}"#,
        &pol,
        ws,
    );
    assert_eq!(agy_block_config.exit_code, 0);
    assert!(agy_block_config.stdout.as_deref().unwrap_or_default().contains("\"decision\":\"deny\""));

    let agy_allow_pr_draft = evaluate_hook_json(
        r#"{"hookEventName":"PreToolUse","cwd":"/ws/acme","toolCall":{"name":"write_file","args":{"Path":"/ws/acme/.aiwf/pr.md"}}}"#,
        &pol,
        ws,
    );
    assert!(agy_allow_pr_draft.stdout.as_deref().unwrap_or_default().contains("\"decision\":\"allow\""));

    let agy_block_private = evaluate_hook_json(
        r#"{"hookEventName":"PreToolUse","cwd":"/ws/acme","toolCall":{"name":"read_file","args":{"Path":"~/.config/gh/hosts.yml"}}}"#,
        &pol,
        ws,
    );
    assert!(agy_block_private.stdout.as_deref().unwrap_or_default().contains("\"decision\":\"deny\""));
}

#[test]
fn kan_docs_pull_runs_unprompted_publish_asks_and_the_approval_records_are_write_locked() {
    let kan = GuardPolicy { docs_base_branch: String::new(), docs_store: aiwf::schema::DocsStoreKind::Kan, ..policy() };
    let verdict = |command: &str| judge(command, Path::new(WS), &kan);
    for command in ["aiwf docs sync /ws/acme/.aiwf/guard.json", "aiwf docs pull /ws/acme/.aiwf/guard.json", "aiwf docs fetch /ws/acme/.aiwf/guard.json"] {
        assert_eq!(verdict(command), Verdict::Approve, "{command}");
    }
    for command in ["aiwf docs publish /ws/acme/.aiwf/guard.json", "aiwf docs push /ws/acme/.aiwf/guard.json --force", "aiwf docs pr /ws/acme/.aiwf/guard.json"] {
        assert_eq!(verdict(command), Verdict::Defer, "{command}");
    }
    // Rewriting what approval is checked against would approve the agent's own text. The shell
    // is held by the sandbox's denyWrite; the file tools by the guard.
    let ws = Path::new(WS);
    for path in ["/docs/.aiwf/kan-docs-state.json", "/docs/.aiwf/approved/prds/boost/prd.md"] {
        assert!(aiwf::guard::check_write_path(path, ws, &kan).is_some_and(|reason| reason.contains("write-locked")), "{path}");
    }
    assert_eq!(aiwf::guard::check_write_path("/docs/prds/boost/prd.md", ws, &kan), None);
}

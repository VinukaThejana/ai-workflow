use aiwf::docs::{
    BaseStatus, GhOutput, PR_DRAFT_FILE, UpstreamStatus, fetch_docs, open_or_update_pr_rest_with, open_or_update_pr_with,
    parse_pr_draft, pull_docs, push_docs, view_pr_rest_with, view_pr_with,
};
use aiwf::guard::GuardPolicy;
use std::cell::RefCell;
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

/// A docs clone with one commit on `main`, a local bare repo standing in for GitHub, and a
/// teammate clone that can push commits to the remote.
struct DocsFixture {
    policy: GuardPolicy,
    remote: PathBuf,
    teammate: PathBuf,
}

impl DocsFixture {
    fn new(root: &Path) -> Self {
        let remote = root.join("docs.git");
        let docs = root.join("docs");
        let teammate = root.join("teammate");
        let workspace = root.join("ws");
        std::fs::create_dir_all(workspace.join(".aiwf")).unwrap();

        git(root, &["init", "--quiet", "--bare", "--initial-branch=main", &remote.display().to_string()]);
        git(root, &["clone", "--quiet", &remote.display().to_string(), &docs.display().to_string()]);
        git(&docs, &["switch", "--quiet", "-c", "main"]);
        std::fs::write(docs.join("README.md"), "docs\n").unwrap();
        git(&docs, &["add", "README.md"]);
        git(&docs, &["commit", "--quiet", "-m", "init"]);
        git(&docs, &["push", "--quiet", "-u", "origin", "main"]);

        git(root, &["clone", "--quiet", &remote.display().to_string(), &teammate.display().to_string()]);
        let policy = GuardPolicy {
            workspace,
            code_repos: Vec::new(),
            docs,
            docs_base_branch: "main".into(),
            docs_store: aiwf::schema::DocsStoreKind::Git,
            deny: Vec::new(),
        };
        Self { policy, remote, teammate }
    }

    fn teammate_push(&self, branch: &str, file: &str, content: &str) -> String {
        git(&self.teammate, &["fetch", "--quiet", "origin"]);
        if git(&self.teammate, &["branch", "--show-current"]) != branch {
            let exists = Command::new("git")
                .args(["rev-parse", "--verify", "--quiet", &format!("refs/heads/{branch}")])
                .current_dir(&self.teammate)
                .status()
                .unwrap()
                .success();
            if exists {
                git(&self.teammate, &["switch", "--quiet", branch]);
            } else {
                let remote_exists = Command::new("git")
                    .args(["rev-parse", "--verify", "--quiet", &format!("refs/remotes/origin/{branch}")])
                    .current_dir(&self.teammate)
                    .status()
                    .unwrap()
                    .success();
                if remote_exists {
                    git(&self.teammate, &["switch", "--quiet", "--track", &format!("origin/{branch}")]);
                } else {
                    git(&self.teammate, &["switch", "--quiet", "-c", branch]);
                }
            }
        }
        std::fs::write(self.teammate.join(file), content).unwrap();
        git(&self.teammate, &["add", file]);
        git(&self.teammate, &["commit", "--quiet", "-m", &format!("add {file}")]);
        git(&self.teammate, &["push", "--quiet", "origin", &format!("HEAD:{branch}")]);
        git(&self.teammate, &["rev-parse", "HEAD"])
    }
}

#[test]
fn fetch_fast_forwards_base_on_or_off_base_and_detects_merged_branches() {
    let root = tempfile::tempdir().unwrap();
    let fx = DocsFixture::new(root.path());

    // While on `main`, a teammate's commit on `main` is fast-forwarded cleanly.
    let c1 = fx.teammate_push("main", "prd-a.md", "A\n");
    let status = fetch_docs(&fx.policy).unwrap();
    assert_eq!(status.base_status, BaseStatus::FastForwarded { commits: 1 });
    assert_eq!(git(&fx.policy.docs, &["rev-parse", "main"]), c1);

    // Switch to a feature branch and let `main` move ahead again (simulating merged PR).
    git(&fx.policy.docs, &["switch", "--quiet", "-c", "AC-10-old"]);
    let c2 = fx.teammate_push("main", "prd-b.md", "B\n");
    fx.teammate_push("AC-11-teammate", "spec-c.md", "C\n");

    let status = fetch_docs(&fx.policy).unwrap();
    // Local `main` was updated atomically without leaving AC-10-old.
    assert_eq!(status.branch.as_deref(), Some("AC-10-old"));
    assert_eq!(status.base_status, BaseStatus::FastForwarded { commits: 1 });
    assert_eq!(git(&fx.policy.docs, &["rev-parse", "main"]), c2);
    assert!(status.already_merged, "AC-10-old has 0 commits ahead and 1 behind main: {status:#?}");
    assert_eq!(status.upstream, Some(UpstreamStatus::Unpushed));
    assert!(status.remote_branches.contains(&"origin/AC-11-teammate".to_owned()), "{status:#?}");
    let text = status.format();
    assert!(text.contains("already merged into origin/main"), "{text}");
}

#[test]
fn pull_fast_forwards_current_branch_and_refuses_dirty_or_diverged() {
    let root = tempfile::tempdir().unwrap();
    let fx = DocsFixture::new(root.path());

    git(&fx.policy.docs, &["switch", "--quiet", "-c", "AC-12-boost"]);
    std::fs::write(fx.policy.docs.join("draft.md"), "v1\n").unwrap();
    git(&fx.policy.docs, &["add", "draft.md"]);
    git(&fx.policy.docs, &["commit", "--quiet", "-m", "v1"]);
    push_docs(&fx.policy).unwrap();

    // Teammate applies a suggestion on GitHub (pushes to the same branch).
    let suggestion = fx.teammate_push("AC-12-boost", "draft.md", "v2 from review\n");

    // Refuses while working tree is dirty.
    std::fs::write(fx.policy.docs.join("wip.md"), "uncommitted\n").unwrap();
    let dirty_err = pull_docs(&fx.policy).unwrap_err().to_string();
    assert!(dirty_err.contains("uncommitted changes"), "{dirty_err}");
    std::fs::remove_file(fx.policy.docs.join("wip.md")).unwrap();

    // Clean working tree fast-forwards cleanly.
    let pulled = pull_docs(&fx.policy).unwrap();
    assert!(pulled.contains("fast-forwarded AC-12-boost"), "{pulled}");
    assert_eq!(git(&fx.policy.docs, &["rev-parse", "HEAD"]), suggestion);

    // Diverged branch explains how to merge locally.
    fx.teammate_push("AC-12-boost", "remote.md", "remote\n");
    std::fs::write(fx.policy.docs.join("local.md"), "local\n").unwrap();
    git(&fx.policy.docs, &["add", "local.md"]);
    git(&fx.policy.docs, &["commit", "--quiet", "-m", "local"]);
    let diverged = pull_docs(&fx.policy).unwrap_err().to_string();
    assert!(diverged.contains("diverged") && diverged.contains("merge origin/AC-12-boost"), "{diverged}");

    // Pushing while behind hints at pull/fetch+merge.
    let push_err = push_docs(&fx.policy).unwrap_err().to_string();
    assert!(push_err.contains("aiwf docs pull"), "{push_err}");
}

#[test]
fn parses_pr_draft_frontmatter_and_heading_formats() {
    let fm = parse_pr_draft("---\ntitle: \"AC-12: Evening boost\"\ndraft: true\n---\n\n## Summary\nHello\n").unwrap();
    assert_eq!(fm.title, "AC-12: Evening boost");
    assert_eq!(fm.draft, Some(true));
    assert_eq!(fm.body, "## Summary\nHello");

    let heading = parse_pr_draft("\n# Amend AC-12: add cap\n\nDetails here.\n").unwrap();
    assert_eq!(heading.title, "Amend AC-12: add cap");
    assert_eq!(heading.draft, None);
    assert_eq!(heading.body, "Details here.");

    assert!(parse_pr_draft("no heading or frontmatter").is_err());
    assert!(parse_pr_draft("---\ntitle: \"\"\n---\nbody").is_err());
    assert!(parse_pr_draft("---\ntitle: ok\nunknown: 1\n---\nbody").is_err());
}

fn gh_ok(out: &str) -> GhOutput {
    GhOutput { ok: true, not_found: false, out: out.to_owned(), err: String::new() }
}

#[test]
fn pr_creates_updates_and_marks_ready_and_cleans_up_draft_file() {
    let root = tempfile::tempdir().unwrap();
    let fx = DocsFixture::new(root.path());
    git(&fx.policy.docs, &["switch", "--quiet", "-c", "AC-12-boost"]);
    std::fs::write(fx.policy.docs.join("spec.md"), "spec\n").unwrap();
    git(&fx.policy.docs, &["add", "spec.md"]);
    git(&fx.policy.docs, &["commit", "--quiet", "-m", "Spec AC-12"]);

    let draft_file = fx.policy.workspace.join(PR_DRAFT_FILE);

    // 1. Create a draft PR.
    std::fs::write(&draft_file, "---\ntitle: \"AC-12: Boost\"\ndraft: true\n---\n## Summary\nDraft\n").unwrap();
    let calls = RefCell::new(Vec::<(Vec<String>, Option<String>)>::new());
    let created = open_or_update_pr_with(&fx.policy, &|args, _, stdin| {
        calls.borrow_mut().push((args.iter().map(|s| (*s).to_owned()).collect(), stdin.map(ToOwned::to_owned)));
        match args {
            ["auth", "status"] => gh_ok("logged in"),
            ["pr", "list", ..] => gh_ok("[]"),
            ["pr", "create", ..] => gh_ok("https://github.com/acme/docs/pull/7"),
            other => panic!("unexpected gh call: {other:?}"),
        }
    })
    .unwrap();
    assert_eq!(created, "created draft PR: https://github.com/acme/docs/pull/7");
    assert!(!draft_file.exists(), ".aiwf/pr.md is removed after creating the PR");
    assert_eq!(git(&fx.remote, &["rev-parse", "AC-12-boost"]), git(&fx.policy.docs, &["rev-parse", "HEAD"]));
    let create_call = calls.borrow().iter().find(|(args, _)| args[1] == "create").cloned().unwrap();
    assert!(create_call.0.contains(&"--draft".to_owned()), "{create_call:?}");
    assert!(create_call.0.contains(&"--title=AC-12: Boost".to_owned()), "{create_call:?}");
    assert_eq!(create_call.1.as_deref(), Some("## Summary\nDraft"));

    // 2. Update the existing draft PR and mark it ready (`draft: false`).
    std::fs::write(&draft_file, "---\ntitle: \"AC-12: Boost (ready)\"\ndraft: false\n---\n## Summary\nReady\n").unwrap();
    let update_calls = RefCell::new(Vec::<Vec<String>>::new());
    let updated = open_or_update_pr_with(&fx.policy, &|args, _, _| {
        update_calls.borrow_mut().push(args.iter().map(|s| (*s).to_owned()).collect());
        match args {
            ["auth", "status"] => gh_ok("logged in"),
            ["pr", "list", ..] => gh_ok(r#"[{"number":7,"url":"https://github.com/acme/docs/pull/7","isDraft":true}]"#),
            ["pr", "edit", "7", ..] => gh_ok(""),
            ["pr", "ready", "7"] => gh_ok(""),
            other => panic!("unexpected gh call: {other:?}"),
        }
    })
    .unwrap();
    assert_eq!(updated, "updated PR #7 (marked ready for review): https://github.com/acme/docs/pull/7");
    assert!(update_calls.borrow().iter().any(|args| args == &["pr", "ready", "7"]));

    // 3. When `gh` isn't installed, the branch still pushes and returns a clear fallback message.
    std::fs::write(&draft_file, "# AC-12: Fallback\nBody\n").unwrap();
    let fallback = open_or_update_pr_with(&fx.policy, &|_, _, _| GhOutput {
        ok: false,
        not_found: true,
        out: String::new(),
        err: "gh isn't installed".to_owned(),
    })
    .unwrap();
    assert!(fallback.contains("pushed AC-12-boost") && fallback.contains("gh auth login"), "{fallback}");
}

#[test]
fn pr_view_formats_status_checks_reviews_and_inline_comments() {
    let root = tempfile::tempdir().unwrap();
    let fx = DocsFixture::new(root.path());

    // On base branch, lists open PRs.
    let list_out = view_pr_with(&fx.policy, &|args, _, _| match args {
        ["auth", "status"] => gh_ok("ok"),
        ["pr", "list", ..] => gh_ok(r#"[{"number":3,"title":"AC-12: Boost","headRefName":"AC-12-boost","isDraft":false,"url":"https://github.com/acme/docs/pull/3","reviewDecision":"REVIEW_REQUIRED"}]"#),
        other => panic!("unexpected gh call: {other:?}"),
    })
    .unwrap();
    assert!(list_out.contains("#3 `AC-12-boost`") && list_out.contains("REVIEW_REQUIRED"), "{list_out}");

    // On feature branch, shows PR detail, checks, reviews and inline comments.
    git(&fx.policy.docs, &["switch", "--quiet", "-c", "AC-12-boost"]);
    let detail_out = view_pr_with(&fx.policy, &|args, _, _| match args {
        ["auth", "status"] => gh_ok("ok"),
        ["pr", "list", ..] => gh_ok(r#"[{"number":3}]"#),
        ["pr", "view", "3", ..] => gh_ok(
            r#"{
              "number": 3,
              "title": "AC-12: Boost",
              "state": "OPEN",
              "isDraft": false,
              "url": "https://github.com/acme/docs/pull/3",
              "baseRefName": "main",
              "headRefName": "AC-12-boost",
              "mergeStateStatus": "BEHIND",
              "reviewDecision": "CHANGES_REQUESTED",
              "statusCheckRollup": [{"name": "validate", "conclusion": "SUCCESS"}],
              "reviews": [{"author": {"login": "alice"}, "state": "CHANGES_REQUESTED", "body": "Check BR-2 cap", "submittedAt": "2026-12-10T10:00:00Z"}],
              "comments": [{"author": {"login": "bob"}, "body": "Looks close", "createdAt": "2026-12-10T11:00:00Z"}]
            }"#,
        ),
        ["api", "repos/{owner}/{repo}/pulls/3/comments"] => gh_ok(
            r#"[{"user":{"login":"alice"},"path":"specs/AC-12-boost/spec.md","line":42,"body":"Return 400 when cap < 0","created_at":"2026-12-10T10:01:00Z"}]"#,
        ),
        other => panic!("unexpected gh call: {other:?}"),
    })
    .unwrap();
    for expected in [
        "# PR #3: AC-12: Boost",
        "Merge state:** BEHIND",
        "`validate`: SUCCESS",
        "@alice** (CHANGES_REQUESTED, 2026-12-10): Check BR-2 cap",
        "`specs/AC-12-boost/spec.md:42`** (@alice, 2026-12-10): Return 400 when cap < 0",
        "@bob** (2026-12-10): Looks close",
    ] {
        assert!(detail_out.contains(expected), "missing {expected:?} in:\n{detail_out}");
    }
}

#[test]
fn over_rest_a_pr_is_created_updated_and_viewed_without_graphql() {
    let root = tempfile::tempdir().unwrap();
    let fx = DocsFixture::new(root.path());
    git(&fx.policy.docs, &["switch", "--quiet", "-c", "AC-12-boost"]);
    let draft_file = fx.policy.workspace.join(PR_DRAFT_FILE);
    let pr = r#"{"number":7,"title":"AC-12: Boost","state":"open","draft":true,"html_url":"https://github.com/acme/docs/pull/7",
        "merged_at":null,"mergeable_state":"behind","head":{"ref":"AC-12-boost","sha":"abc"},"base":{"ref":"main","sha":"def"}}"#;

    // Answers by method and path; `open` is what the PR search finds.
    let sent = RefCell::new(Vec::<(String, serde_json::Value)>::new());
    let github = |open: String| {
        let sent = &sent;
        move |args: &[&str], _: &Path, stdin: Option<&str>| {
            let ["api", url, "-X", method, ..] = args else { panic!("not a REST call: {args:?}") };
            let path = url.split_once("/docs/").expect("the docs repo's path").1;
            if let Some(body) = stdin {
                sent.borrow_mut().push((format!("{method} {path}"), serde_json::from_str(body).unwrap()));
            }
            match (*method, path) {
                ("GET", "pulls") => {
                    assert!(args.iter().any(|arg| arg.starts_with("head=") && arg.ends_with(":AC-12-boost")), "{args:?}");
                    gh_ok(&open)
                }
                ("POST", "pulls") | ("PATCH" | "GET", "pulls/7") => gh_ok(pr),
                ("GET", "pulls/7/reviews") => gh_ok(r#"[{"user":{"login":"alice"},"state":"APPROVED","body":null,"submitted_at":"2026-12-10T10:00:00Z"}]"#),
                ("GET", "pulls/7/comments") => gh_ok(r#"[{"user":{"login":"alice"},"path":"spec.md","line":4,"body":"Cap?","created_at":"2026-12-10T10:01:00Z"}]"#),
                ("GET", "issues/7/comments") => gh_ok(r#"[{"user":{"login":"bob"},"body":"Looks close","created_at":"2026-12-10T11:00:00Z"}]"#),
                ("GET", "commits/abc/check-runs") => GhOutput { ok: false, not_found: false, out: String::new(), err: "HTTP 403".into() },
                other => panic!("unexpected call: {other:?}"),
            }
        }
    };

    std::fs::write(&draft_file, "---\ntitle: \"AC-12: Boost\"\ndraft: true\n---\nBody\n").unwrap();
    let created = open_or_update_pr_rest_with(&fx.policy, &github("[]".into())).unwrap();
    assert_eq!(created, "created draft PR: https://github.com/acme/docs/pull/7");
    assert!(!draft_file.exists());
    let (call, body) = sent.borrow()[0].clone();
    assert_eq!(call, "POST pulls");
    assert_eq!(body, serde_json::json!({ "title": "AC-12: Boost", "body": "Body", "head": "AC-12-boost", "base": "main", "draft": true }));

    std::fs::write(&draft_file, "---\ntitle: \"AC-12: Boost\"\ndraft: false\n---\nReady\n").unwrap();
    let updated = open_or_update_pr_rest_with(&fx.policy, &github(format!("[{pr}]"))).unwrap();
    assert!(updated.contains("updated PR #7") && updated.contains("mark it ready for review on GitHub"), "{updated}");
    assert_eq!(sent.borrow()[1].0, "PATCH pulls/7");

    let viewed = view_pr_rest_with(&fx.policy, &github(format!("[{pr}]"))).unwrap();
    for expected in ["# PR #7: AC-12: Boost [draft]", "State:** OPEN", "Merge state:** BEHIND", "@alice** (APPROVED", "`spec.md:4`** (@alice", "@bob** (2026-12-10): Looks close"] {
        assert!(viewed.contains(expected), "missing {expected:?} in:\n{viewed}");
    }
}

#[test]
fn docs_operations_never_run_git_hooks() {
    let root = tempfile::tempdir().unwrap();
    let fx = DocsFixture::new(root.path());
    let marker = root.path().join("hook-ran");
    for hook_name in ["post-merge", "pre-push"] {
        let hook = fx.policy.docs.join(".git/hooks").join(hook_name);
        std::fs::write(&hook, format!("#!/bin/sh\ntouch {}\n", marker.display())).unwrap();
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    fx.teammate_push("main", "a.md", "a\n");
    fetch_docs(&fx.policy).unwrap();
    git(&fx.policy.docs, &["switch", "--quiet", "-c", "AC-12-hooks"]);
    std::fs::write(fx.policy.docs.join("b.md"), "b\n").unwrap();
    git(&fx.policy.docs, &["add", "b.md"]);
    git(&fx.policy.docs, &["commit", "--quiet", "-m", "b"]);
    push_docs(&fx.policy).unwrap();
    fx.teammate_push("AC-12-hooks", "c.md", "c\n");
    pull_docs(&fx.policy).unwrap();

    assert!(!marker.exists(), "git hooks in the docs repo must never execute");
}

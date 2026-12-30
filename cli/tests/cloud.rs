use aiwf::cloud::{CloudSession, Layout, adapt_user_config, add_settings, bootstrap_settings, locate};
use aiwf::git::remote_slug;
use aiwf::schema::UserConfig;
use serde_json::{Value, json};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

fn git(cwd: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(["-c", "user.name=test", "-c", "user.email=test@example.com"])
        .args(args)
        .current_dir(cwd)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(output.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

const CONFIG: &str = r#"project: acme
workspace: ~/somewhere/else
docs: { baseBranch: main }
repos:
  - { name: acme-api, remote: "git@github.com:acme/acme-api.git", baseBranch: development, language: typescript }
layers:
  - { id: api, name: API, repos: [acme-api], contract: types, surface: "[Backend]" }
deny: ["**/.env*"]
"#;

/// A cloud VM: a home folder, and a session folder holding shallow, single-branch clones that sit
/// on the session's own branch, with an `origin` that isn't the URL in aiwf.yaml.
struct Vm {
    root: tempfile::TempDir,
}

impl Vm {
    fn new() -> Self {
        let vm = Self { root: tempfile::tempdir().unwrap() };
        std::fs::create_dir_all(vm.home()).unwrap();
        std::fs::create_dir_all(vm.session()).unwrap();
        vm.attach("acme-docs", &[("aiwf.yaml", CONFIG)]);
        vm.attach("acme-api", &[("index.ts", "one"), (".env", "SECRET=1")]);
        vm
    }

    fn home(&self) -> PathBuf {
        self.root.path().join("home")
    }

    fn session(&self) -> PathBuf {
        self.root.path().join("session")
    }

    fn settings(&self) -> Value {
        serde_json::from_str(&std::fs::read_to_string(self.home().join(".claude/settings.json")).unwrap()).unwrap()
    }

    /// Creates `acme/<name>` with two commits on `main` and one more on `development`, then clones it.
    fn attach(&self, name: &str, files: &[(&str, &str)]) {
        let remote = self.root.path().join("acme").join(format!("{name}.git"));
        let seed = self.root.path().join("seed").join(name);
        std::fs::create_dir_all(&seed).unwrap();
        git(&seed, &["init", "--quiet", "--initial-branch=main"]);
        git(&seed, &["commit", "--quiet", "--allow-empty", "-m", "first"]);
        for (file, content) in files {
            std::fs::write(seed.join(file), content).unwrap();
        }
        git(&seed, &["add", "--all"]);
        git(&seed, &["commit", "--quiet", "-m", "second"]);
        git(&seed, &["branch", "development"]);
        git(&seed, &["clone", "--quiet", "--bare", ".", &remote.display().to_string()]);

        let url = format!("file://{}", remote.display());
        git(&self.session(), &["clone", "--quiet", "--depth=1", "--branch=main", &url, name]);
        git(&self.session().join(name), &["switch", "--quiet", "--no-track", "-c", "claude/session"]);
    }

    fn aiwf(&self, args: &[&str], cloud: bool, stdin: &Value) -> Output {
        let mut command = Command::new(env!("CARGO_BIN_EXE_aiwf"));
        command
            .args(args)
            .current_dir(self.session())
            .env("HOME", self.home())
            .env("PATH", "/usr/bin:/bin")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            // No test may reach the network (sync looks for a newer release).
            .env("GIT_ALLOW_PROTOCOL", "file")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for name in ["XDG_CONFIG_HOME", "XDG_CACHE_HOME", "AIWF_CONFIG", "AIWF_DOCS", "CLAUDE_CODE_REMOTE"] {
            command.env_remove(name);
        }
        if cloud {
            command.env("CLAUDE_CODE_REMOTE", "true");
        }
        let mut child = command.spawn().unwrap();
        // A command that refuses early may close its stdin first.
        let _ = child.stdin.take().unwrap().write_all(stdin.to_string().as_bytes());
        child.wait_with_output().unwrap()
    }

    fn guard(&self, command: &str) -> Output {
        self.aiwf(&["cloud", "guard"], true, &json!({ "tool_name": "Bash", "cwd": self.session(), "tool_input": { "command": command } }))
    }

    /// Runs the session-start hook and returns the context it gives Claude.
    fn start(&self) -> String {
        let output = self.aiwf(&["cloud", "start"], true, &json!({ "cwd": self.session() }));
        let answer: Value = serde_json::from_slice(&output.stdout).expect("the hook prints only JSON");
        assert_eq!(answer["hookSpecificOutput"]["reloadSkills"], true);
        answer["hookSpecificOutput"]["additionalContext"].as_str().unwrap().to_owned()
    }
}

#[test]
fn a_cloud_session_gets_a_guarded_workspace_around_its_attached_repos() {
    let vm = Vm::new();
    let installed = vm.aiwf(&["cloud", "install"], true, &Value::Null);
    assert!(installed.status.success(), "{installed:?}");
    assert_eq!(vm.guard("ls").status.code(), Some(2), "nothing runs before the workspace exists");

    let context = vm.start();
    let workspace = vm.session();
    assert!(context.contains(&format!("Read {}/CLAUDE.md", workspace.display())), "{context}");
    assert!(context.contains("1 synced, 0 skipped"), "{context}");
    assert!(workspace.join(".claude/skills/spec/SKILL.md").is_file());

    // The attached clone moved off the session branch, with the history that pins need.
    let clone = workspace.join("acme-api");
    assert_eq!(git(&clone, &["branch", "--show-current"]), "development");
    assert_eq!(git(&clone, &["rev-list", "--count", "HEAD"]), "2");

    // The project's rules are in the VM's own settings, next to the hooks.
    let settings = vm.settings();
    let rules = settings["permissions"].to_string();
    for expected in ["acme-api/index.ts", "acme-api/.env", "aiwf issue create *", "aiwf repo add *"] {
        assert!(rules.contains(expected), "missing {expected}: {rules}");
    }
    assert!(settings["hooks"]["PreToolUse"][0]["hooks"][0]["command"].as_str().unwrap().ends_with("cloud guard"));

    assert_eq!(vm.guard("git -C acme-api push").status.code(), Some(2));
    assert!(String::from_utf8_lossy(&vm.guard("git -C acme-api log").stdout).contains("allow"));

    // A resumed session runs the hook again: same settings, no duplicates.
    vm.start();
    assert_eq!(vm.settings(), settings);
}

#[test]
fn unpushed_work_on_a_session_branch_is_never_left_behind() {
    let vm = Vm::new();
    let clone = vm.session().join("acme-api");
    git(&clone, &["commit", "--quiet", "--allow-empty", "-m", "unpushed"]);
    let context = vm.start();
    assert!(context.contains("on branch 'claude/session', expected 'development'"), "{context}");
    assert_eq!(git(&clone, &["branch", "--show-current"]), "claude/session");
}

#[test]
fn a_session_without_a_workspace_says_why_and_stays_blocked() {
    let vm = Vm::new();
    std::fs::remove_file(vm.session().join("acme-docs/aiwf.yaml")).unwrap();
    let context = vm.start();
    assert!(context.contains("no attached repo has an aiwf.yaml"), "{context}");
    assert_eq!(vm.guard("ls").status.code(), Some(2));
}

#[test]
fn outside_a_cloud_session_nothing_is_changed() {
    let vm = Vm::new();
    for action in ["install", "start", "guard"] {
        assert_eq!(vm.aiwf(&["cloud", action], false, &Value::Null).status.code(), Some(2), "{action}");
    }
    assert!(!vm.home().join(".claude").exists());
}

#[test]
fn locates_the_docs_folder_and_the_folder_holding_the_clones() {
    let root = tempfile::tempdir().unwrap();
    let docs = root.path().join("acme-docs");
    let api = root.path().join("acme-api");
    let plain = root.path().join("elsewhere/docs");
    for dir in [&docs.join(".git"), &api.join(".git"), &plain] {
        std::fs::create_dir_all(dir).unwrap();
    }
    std::fs::write(plain.join("aiwf.yaml"), "").unwrap();
    let layout = |docs: &Path| Layout { docs: docs.to_path_buf(), workspace: root.path().to_path_buf() };

    // A remote docs store: no attached repo has the config, so the variable names it.
    assert_eq!(locate(root.path(), Some(&plain)).unwrap(), layout(&plain));
    assert_eq!(locate(&api, Some(&plain)).unwrap(), layout(&plain));

    std::fs::write(docs.join("aiwf.yaml"), "").unwrap();
    assert_eq!(locate(root.path(), None).unwrap(), layout(&docs));
    assert_eq!(locate(&docs, None).unwrap(), layout(&docs));

    std::fs::write(api.join("aiwf.yaml"), "").unwrap();
    assert!(locate(root.path(), None).unwrap_err().to_string().contains("one project's docs repo per session"));
}

#[test]
fn a_cloud_config_reaches_github_over_https_unless_the_person_rewrote_it() {
    let mut user: UserConfig =
        serde_norway::from_str("remoteRewrites: [{ from: \"git@github.com:acme/\", to: \"https://mirror.example.com/\" }]").unwrap();
    let session = CloudSession { project: "acme".into(), workspace: "/session".into() };
    adapt_user_config(&mut user, Some(&session));
    assert_eq!(user.resolve_remote("git@github.com:other/api.git"), "https://github.com/other/api.git");
    assert_eq!(user.resolve_remote("git@github.com:acme/api.git"), "https://mirror.example.com/api.git");
    assert_eq!(&*user.workspaces["acme"], "/session");
}

#[test]
fn added_settings_keep_what_is_there_and_never_replace_a_broken_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    std::fs::write(&path, r#"{"model":"opus","permissions":{"deny":["Read(~/x)"]}}"#).unwrap();
    add_settings(&path, &bootstrap_settings(Path::new("/usr/local/bin/aiwf"))).unwrap();
    let merged: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!((&merged["model"], &merged["permissions"]["deny"][0]), (&json!("opus"), &json!("Read(~/x)")));
    assert!(merged["hooks"]["SessionStart"].is_array());

    std::fs::write(&path, "{ not json").unwrap();
    assert!(add_settings(&path, &json!({})).is_err());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ not json");
}

#[test]
fn a_repo_is_named_the_same_through_any_url() {
    for url in [
        "git@github.com:acme/api.git",
        "https://github.com/acme/api",
        "ssh://git@github.com/acme/api.git/",
        "http://local_proxy@127.0.0.1:4000/git/acme/api",
    ] {
        assert_eq!(remote_slug(url), Some(("acme", "api")), "{url}");
    }
    assert_eq!(remote_slug("api"), None);
}

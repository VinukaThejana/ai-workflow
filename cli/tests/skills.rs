use aiwf::skills::{
    AGENT_SKILLS_DIR, AGENTS, MANIFEST_FILE, PLACEHOLDERS, REFERENCE, REFERENCE_DIR, SKILLS, SKILLS_DIR, Skill, SkillContext,
    TRACKER_OFF, TrackerTerms,
    install_reference, install_skills,
};
use std::path::Path;

const ALPHA: Skill = Skill {
    name: "alpha",
    files: &[("SKILL.md", "---\nname: alpha\ndescription: alpha\ndisable-model-invocation: true\n---\nProject {{project}}, docs at {{docs}}.")],
};
const BETA: Skill = Skill { name: "beta", files: &[("SKILL.md", "beta"), ("templates/prd.md", "# PRD")] };

fn context(workspace: &Path) -> SkillContext<'_> {
    let tracker = TrackerTerms {
        name: "Jira",
        clarification: "CLARIFICATION",
        status_word: "status",
        key_example: "PROJ-123",
        setup: "It needs a token.",
        notes: "- a note",
    };
    SkillContext { project: "acme", docs: Path::new("/docs/acme"), workspace, base_branch: "main", tracker, sandboxed: true, docs_store: aiwf::schema::DocsStoreKind::Git }
}

#[test]
fn installs_rendered_skills_and_removes_only_the_ones_it_installed_before() {
    let workspace = tempfile::tempdir().unwrap();
    let ws = workspace.path();
    let skills = ws.join(SKILLS_DIR);
    let agent_skills = ws.join(AGENT_SKILLS_DIR);

    // Someone's own skill in either folder must survive every sync.
    std::fs::create_dir_all(skills.join("my-notes")).unwrap();
    std::fs::write(skills.join("my-notes/SKILL.md"), "mine").unwrap();
    std::fs::create_dir_all(agent_skills.join("my-notes")).unwrap();
    std::fs::write(agent_skills.join("my-notes/SKILL.md"), "mine-portable").unwrap();

    install_skills(ws, &[ALPHA, BETA], &context(ws)).unwrap();
    let claude_alpha = std::fs::read_to_string(skills.join("alpha/SKILL.md")).unwrap();
    let portable_alpha = std::fs::read_to_string(agent_skills.join("alpha/SKILL.md")).unwrap();
    assert!(claude_alpha.contains("disable-model-invocation: true") && claude_alpha.contains("Project acme, docs at /docs/acme."));
    assert!(!portable_alpha.contains("disable-model-invocation") && portable_alpha.contains("Project acme, docs at /docs/acme."));
    assert_eq!(std::fs::read_to_string(skills.join("beta/templates/prd.md")).unwrap(), "# PRD");
    assert_eq!(std::fs::read_to_string(agent_skills.join("beta/templates/prd.md")).unwrap(), "# PRD");

    // A newer binary that no longer ships `beta`.
    install_skills(ws, &[ALPHA], &context(ws)).unwrap();
    assert!(!skills.join("beta").exists());
    assert!(!agent_skills.join("beta").exists());
    assert!(skills.join("alpha/SKILL.md").is_file());
    assert!(agent_skills.join("alpha/SKILL.md").is_file());
    assert_eq!(std::fs::read_to_string(skills.join("my-notes/SKILL.md")).unwrap(), "mine");
    assert_eq!(std::fs::read_to_string(agent_skills.join("my-notes/SKILL.md")).unwrap(), "mine-portable");
    assert_eq!(std::fs::read_to_string(ws.join(MANIFEST_FILE)).unwrap().trim(), "[\n  \"alpha\"\n]");
}

#[test]
fn every_shipped_skill_has_a_name_and_description_and_no_unfilled_placeholder() {
    let ws = Path::new("/ws/acme");
    for skill in SKILLS {
        let (_, source) = skill.files.iter().find(|(file, _)| *file == "SKILL.md").expect("a SKILL.md");
        assert!(source.contains(&format!("name: {}", skill.name)), "{}: name must match its folder", skill.name);
        assert!(source.contains("\ndescription: "), "{}: needs a description", skill.name);

        for (file, contents) in skill.files.iter() {
            let rendered = render(contents, ws);
            assert!(!rendered.contains("{{"), "{}/{file}: unknown placeholder left after rendering", skill.name);
        }
    }
    for (file, contents) in REFERENCE.iter().chain(AGENTS).chain([&("tracker-off.md", TRACKER_OFF)]) {
        assert!(!render(contents, ws).contains("{{"), "{file}: unknown placeholder left after rendering");
    }
}

fn render(template: &str, ws: &Path) -> String {
    context(ws).render(template)
}

/// Skills point at reference files, at sibling files ("`template.md` from this skill folder") and
/// at other skills' files ("`../prd/template.md`"). Every pointer must land on a shipped file.
#[test]
fn every_file_a_skill_points_at_is_shipped() {
    let reference_names: Vec<&str> = REFERENCE.iter().map(|(name, _)| *name).collect();
    let shipped = |skill: &str, file: &str| {
        SKILLS.iter().any(|candidate| candidate.name == skill && candidate.files.iter().any(|(name, _)| *name == file))
    };
    let reference = regex::Regex::new(r"\.aiwf/reference/([a-z-]+\.md)").unwrap();
    let sibling = regex::Regex::new(r"`([a-z-]+\.md)` from this skill folder").unwrap();
    let other = regex::Regex::new(r"`\.\./([a-z-]+)/([a-z-]+\.md)`").unwrap();

    for skill in SKILLS {
        for (file, contents) in skill.files.iter() {
            for capture in reference.captures_iter(contents) {
                assert!(reference_names.contains(&&capture[1]), "{}/{file} points at missing reference {}", skill.name, &capture[1]);
            }
            for capture in sibling.captures_iter(contents) {
                assert!(shipped(skill.name, &capture[1]), "{}/{file} points at missing sibling {}", skill.name, &capture[1]);
            }
            for capture in other.captures_iter(contents) {
                assert!(shipped(&capture[1], &capture[2]), "{}/{file} points at missing ../{}/{}", skill.name, &capture[1], &capture[2]);
            }
        }
    }
}

#[test]
fn reference_is_replaced_wholesale_on_each_install() {
    let workspace = tempfile::tempdir().unwrap();
    let ws = workspace.path();
    install_reference(ws, &[("old.md", "old")], &context(ws)).unwrap();
    install_reference(ws, &[("new.md", "{{project}}")], &context(ws)).unwrap();
    assert!(!ws.join(REFERENCE_DIR).join("old.md").exists());
    assert_eq!(std::fs::read_to_string(ws.join(REFERENCE_DIR).join("new.md")).unwrap(), "acme");
}

/// The template's tracker block swapped for `tracker`, as YAML.
fn config_with_tracker(tracker: &str) -> aiwf::schema::WorkflowConfig {
    let yaml = aiwf::init::workflow_template().replacen("tracker:\n  kind: none\n", tracker, 1);
    serde_norway::from_str(&yaml).unwrap()
}

/// `tracker.md` for `config`, rendered as sync would.
fn tracker_reference(config: &aiwf::schema::WorkflowConfig) -> String {
    let template = aiwf::skills::project_reference(config).into_iter().find(|(name, _)| *name == "tracker.md").unwrap().1;
    let ws = Path::new("/ws/acme");
    SkillContext { tracker: TrackerTerms::of(config), ..context(ws) }.render(template)
}

#[test]
fn a_project_without_a_tracker_gets_the_offline_reference() {
    let off = config_with_tracker("tracker:\n  kind: none\n");
    let rendered = tracker_reference(&off);
    assert!(rendered.starts_with("# Issue tracker (off for acme)"), "{rendered}");
    assert!(rendered.contains("## Tracker to-do") && rendered.contains("**CLARIFICATION**"), "{rendered}");

    // A tracker switched off with `enabled: false` is offline too, but keeps its own words.
    let kan_off = config_with_tracker(KAN.replace("kind: kan", "kind: kan\n  enabled: false").as_str());
    let rendered = tracker_reference(&kan_off);
    assert!(rendered.starts_with("# Issue tracker (off for"), "{rendered}");
    assert!(rendered.contains("by hand in Kan") && rendered.contains("**Clarification**") && rendered.contains("`BET-12`"), "{rendered}");
}

const KAN: &str = "tracker:\n  kind: kan\n  site: https://hasthiya-kan.vercel.app\n  board: u53izm228xhr\n  defaultList: Backlog\n  clarificationList: Clarification\n";

#[test]
fn every_tracker_renders_its_own_words_into_the_reference() {
    for (tracker, expected) in [
        (KAN, ["# Issue tracker: Kan", "$AIWF_KAN_TOKEN", "to **Clarification**", "move it to that list", "`BET-12`"]),
        (
            "tracker:\n  kind: linear\n  team: ENG\n  clarificationState: Needs info\n",
            ["# Issue tracker: Linear", "$AIWF_LINEAR_TOKEN", "to **Needs info**", "move it to that state", "`PROJ-123`"],
        ),
        (
            "tracker:\n  kind: github\n  repo: acme/issues\n  clarificationLabel: needs-info\n",
            ["# Issue tracker: GitHub Issues", "$AIWF_GITHUB_TOKEN", "to **needs-info**", "`GH-123`", "open` or `closed`"],
        ),
        (
            "jira: { site: acme.atlassian.net, project: AC, intakeProjects: [AC], issueTypes: { epic: E, task: T, bug: B }, links: { blocks: B, defect: D }, clarificationStatus: CLARIFICATION }\n",
            ["# Issue tracker: Jira", "$AIWF_JIRA_TOKEN", "to **CLARIFICATION**", "--type <name>", "move it to that status"],
        ),
    ] {
        let rendered = tracker_reference(&config_with_tracker(tracker));
        assert!(rendered.contains("aiwf issue --docs \"/docs/acme\" list"), "{rendered}");
        assert!(!rendered.contains("{{"), "unfilled placeholder: {rendered}");
        for text in expected {
            assert!(rendered.contains(text), "missing {text:?} in:\n{rendered}");
        }
    }
}

#[test]
fn every_placeholder_is_one_render_fills() {
    let rendered = render(&PLACEHOLDERS.concat(), Path::new("/ws/acme"));
    assert!(!rendered.contains("{{"), "{rendered}");
}

#[test]
fn the_sync_step_runs_docs_sync_in_both_modes_with_org_fallback_when_sandboxed() {
    let ws = Path::new("/ws/acme");
    let sandboxed = context(ws);
    let open = SkillContext { sandboxed: false, ..context(ws) };
    let step = "{{sync_step}}";
    let rendered_sandboxed = sandboxed.render(step);
    assert!(rendered_sandboxed.contains("aiwf docs sync /ws/acme/.aiwf/guard.json"), "{rendered_sandboxed}");
    assert!(rendered_sandboxed.contains("! aiwf sync \"/docs/acme\""), "{rendered_sandboxed}");
    let rendered_open = open.render(step);
    assert!(rendered_open.contains("aiwf docs sync /ws/acme/.aiwf/guard.json") && !rendered_open.contains('!'), "{rendered_open}");
}

/// With `docs.store: kan` no skill tells the agent to branch, commit or open a PR in the docs
/// folder; they pull and publish instead. Git projects never see the Kan words.
#[test]
fn each_docs_store_renders_only_its_own_workflow() {
    let ws = Path::new("/ws/acme");
    let kan = SkillContext { docs_store: aiwf::schema::DocsStoreKind::Kan, ..context(ws) };
    let files = || SKILLS.iter().flat_map(|skill| skill.files.iter()).chain(REFERENCE.iter());
    let (mut kan_all, mut git_all) = (String::new(), String::new());
    for (file, contents) in files() {
        let rendered = kan.render(contents);
        assert!(!rendered.contains("{{"), "{file}: unfilled placeholder in kan mode");
        for git_only in ["aiwf docs pr ", "pr.md", "git -C \"/docs/acme\"", "git -C /docs/acme", "origin/main", "docs PR"] {
            assert!(!rendered.contains(git_only), "{file}: kan mode still says {git_only:?}");
        }
        kan_all.push_str(&rendered);
        git_all.push_str(&render(contents, ws));
    }
    for kan_only in ["## Kan docs board", "aiwf docs publish /ws/acme/.aiwf/guard.json", "/docs/acme/.aiwf/approved/", "Never set `status: approved` yourself"] {
        assert!(kan_all.contains(kan_only), "kan mode lacks {kan_only:?}");
        assert!(!git_all.contains(kan_only), "git mode says {kan_only:?}");
    }

    // All other remote stores and local render cleanly with no leftover placeholders or wrong-store wording.
    use aiwf::schema::DocsStoreKind;
    for (store, heading) in [
        (DocsStoreKind::Jira, "## Jira docs store"),
        (DocsStoreKind::Confluence, "## Confluence docs store"),
        (DocsStoreKind::Linear, "## Linear docs store"),
        (DocsStoreKind::GitHub, "## GitHub Issues docs store"),
        (DocsStoreKind::Local, "## Local docs folder"),
    ] {
        let ctx = SkillContext { docs_store: store, ..context(ws) };
        let mut all = String::new();
        for (file, contents) in files() {
            let rendered = ctx.render(contents);
            assert!(!rendered.contains("{{"), "{file}: unfilled placeholder in {store:?} mode");
            for git_only in ["aiwf docs pr ", "pr.md", "git -C \"/docs/acme\"", "origin/main", "docs PR"] {
                assert!(!rendered.contains(git_only), "{file}: {store:?} mode still says {git_only:?}");
            }
            if store == DocsStoreKind::Local {
                assert!(!rendered.contains("aiwf docs publish"), "{file}: local mode shouldn't say publish");
            }
            all.push_str(&rendered);
        }
        assert!(all.contains(heading), "{store:?} mode lacks {heading:?}");
    }
}

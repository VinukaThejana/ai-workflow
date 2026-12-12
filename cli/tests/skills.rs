use aiwf::skills::{
    AGENT_SKILLS_DIR, AGENTS, JIRA_OFF, MANIFEST_FILE, REFERENCE, REFERENCE_DIR, SKILLS, SKILLS_DIR, Skill, SkillContext,
    install_reference, install_skills,
};
use std::path::Path;

const ALPHA: Skill = Skill {
    name: "alpha",
    files: &[("SKILL.md", "---\nname: alpha\ndescription: alpha\ndisable-model-invocation: true\n---\nProject {{project}}, docs at {{docs}}.")],
};
const BETA: Skill = Skill { name: "beta", files: &[("SKILL.md", "beta"), ("templates/prd.md", "# PRD")] };

fn context(workspace: &Path) -> SkillContext<'_> {
    SkillContext { project: "acme", docs: Path::new("/docs/acme"), workspace, base_branch: "main", clarification_status: "CLARIFICATION", sandboxed: true }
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
    for (file, contents) in REFERENCE.iter().chain(AGENTS).chain([&("jira-off.md", JIRA_OFF)]) {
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

#[test]
fn a_project_with_jira_off_gets_the_jira_off_reference() {
    let yaml = aiwf::init::workflow_template(); // Jira is off in the template
    let off: aiwf::schema::WorkflowConfig = serde_norway::from_str(&yaml).unwrap();
    let on: aiwf::schema::WorkflowConfig = serde_norway::from_str(&yaml.replacen("enabled: false", "enabled: true", 1)).unwrap();
    let jira = |config| aiwf::skills::project_reference(config).into_iter().find(|(name, _)| *name == "jira.md").unwrap().1;
    assert!(jira(&on).contains("aiwf jira --docs"));
    assert!(jira(&off).starts_with("# Jira (off for"));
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

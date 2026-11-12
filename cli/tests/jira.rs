use aiwf::jira::{adf_to_text, markdown_to_adf, pick_transition};
use serde_json::json;

#[test]
fn markdown_becomes_adf_headings_lists_and_paragraphs() {
    let adf = markdown_to_adf("## Open questions\n\n- Q-1 (owner: Finance): which GL?\n- Q-2 (owner: PM): cap?\n\nSee prds/rider/prd.md\nfor details.\n\n1. first\n2. second");
    let types: Vec<&str> = adf["content"].as_array().unwrap().iter().map(|block| block["type"].as_str().unwrap()).collect();
    assert_eq!(types, ["heading", "bulletList", "paragraph", "orderedList"]);
    assert_eq!(adf["content"][0]["attrs"]["level"], 2);
    assert_eq!(adf["content"][1]["content"].as_array().unwrap().len(), 2);
    assert_eq!(adf["content"][2]["content"][0]["text"], "See prds/rider/prd.md for details.");
}

#[test]
fn adf_reads_back_as_text() {
    let back = adf_to_text(&markdown_to_adf("# Title\n\nBody line.\n\n- one\n- two"));
    assert_eq!(back.trim(), "# Title\n\nBody line.\n\n- one\n- two");
}

#[test]
fn picks_the_transition_by_target_status_ignoring_case() {
    let transitions = json!({ "transitions": [
        { "id": "11", "name": "Start", "to": { "name": "In Progress" } },
        { "id": "31", "name": "Needs info", "to": { "name": "CLARIFICATION" } },
    ]});
    assert_eq!(pick_transition(&transitions, "clarification").as_deref(), Some("31"));
    assert_eq!(pick_transition(&transitions, "Done"), None);
}

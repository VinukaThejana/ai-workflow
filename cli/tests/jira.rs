use aiwf::tracker::jira::{adf_to_text, markdown_to_adf, pick_transition};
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

mod support;

use aiwf::schema::Jira;
use aiwf::tracker::jira::{JiraClient, list_jql};
use aiwf::tracker::{IssueTracker, NewIssue};
use support::{MockServer, route};

fn jira_config() -> Jira {
    serde_norway::from_str(
        "site: acme.atlassian.net\nproject: AC\nintakeProjects: [AC]\nissueTypes: { epic: Epic, task: Story, bug: Bug }\nlinks: { blocks: Blocks, defect: Defect }\nclarificationStatus: CLARIFICATION\n",
    )
    .unwrap()
}

#[test]
fn list_quotes_the_project_and_status_in_jql() {
    assert_eq!(list_jql("AC", None), r#"project = "AC" ORDER BY updated DESC"#);
    assert_eq!(list_jql("AC", Some(r#"In "Review""#)), r#"project = "AC" AND status = "In \"Review\"" ORDER BY updated DESC"#);
}

#[test]
fn create_defaults_to_the_configured_task_type_and_moves_the_issue_when_asked() {
    let server = MockServer::start(vec![
        route("POST", "/rest/api/3/issue", 201, json!({ "key": "AC-40" })),
        route("GET", "/rest/api/3/issue/AC-40/transitions", 200, json!({ "transitions": [{ "id": "31", "to": { "name": "CLARIFICATION" } }] })),
        route("POST", "/rest/api/3/issue/AC-40/transitions", 204, serde_json::Value::Null),
    ]);
    let client = JiraClient::new(&server.url, "me@acme.com", "token", jira_config());
    let issue = NewIssue { summary: "Boost", body: "Body", issue_type: None, labels: &[], status: Some("clarification") };
    assert_eq!(client.create(&issue).unwrap(), "AC-40");
    let requests = server.requests();
    assert_eq!(requests[0].json()["fields"]["issuetype"], json!({ "name": "Story" }));
    assert_eq!(requests[2].json(), json!({ "transition": { "id": "31" } }));
    assert!(requests[0].authorization.as_deref().is_some_and(|auth| auth.starts_with("Basic ")));
}

#[test]
fn list_reads_search_results() {
    let server = MockServer::start(vec![route("GET", "/rest/api/3/search/jql", 200, json!({ "issues": [
        { "key": "AC-12", "fields": { "summary": "Boost", "status": { "name": "To Do" }, "labels": ["backend"] } },
    ] }))]);
    let client = JiraClient::new(&server.url, "me@acme.com", "token", jira_config());
    let issues = client.list(Some("To Do")).unwrap();
    assert_eq!((issues[0].key.as_str(), issues[0].status.as_str()), ("AC-12", "To Do"));
    assert!(server.calls()[0].starts_with("GET /rest/api/3/search/jql?jql=project"), "{:?}", server.calls());
}

//! The GitHub Issues client against a local mock REST API.

mod support;

use aiwf::schema::GitHub;
use aiwf::tracker::github::{GitHubClient, list_query, number};
use aiwf::tracker::{IssueTracker, NewIssue};
use serde_json::json;
use support::{MockServer, route};

fn client(server: &MockServer) -> GitHubClient {
    let config: GitHub = serde_norway::from_str("repo: acme/issues\nclarificationLabel: needs info\n").unwrap();
    GitHubClient::new(&server.url, "ghp_secret", config)
}

#[test]
fn keys_are_issue_numbers() {
    assert_eq!(number("GH-42").unwrap(), 42);
    assert!(number("AC-42").is_err());
}

#[test]
fn show_reads_the_issue_and_its_comments() {
    let server = MockServer::start(vec![
        route("GET", "/repos/acme/issues/issues/7", 200, json!({
            "number": 7, "title": "Evening boost", "state": "open", "body": "After 6pm.",
            "html_url": "https://github.com/acme/issues/issues/7", "labels": [{ "name": "needs info" }],
        })),
        route("GET", "/repos/acme/issues/issues/7/comments", 200, json!([
            { "user": { "login": "priya" }, "created_at": "2026-12-01T09:00:00Z", "body": "Which riders?" },
        ])),
    ]);
    let view = client(&server).show("GH-7").unwrap();
    assert_eq!(view.key, "GH-7");
    assert_eq!(view.labels, ["needs info"]);
    assert_eq!((view.comments[0].author.as_str(), view.comments[0].date.as_str()), ("priya", "2026-12-01"));
    assert_eq!(server.requests()[0].authorization.as_deref(), Some("Bearer ghp_secret"));
}

#[test]
fn list_leaves_out_pull_requests_and_maps_status_to_state_or_label() {
    let server = MockServer::start(vec![route("GET", "/repos/acme/issues/issues", 200, json!([
        { "number": 7, "title": "Boost", "state": "open", "labels": [] },
        { "number": 8, "title": "A PR", "state": "open", "labels": [], "pull_request": { "url": "x" } },
    ]))]);
    let keys: Vec<String> = client(&server).list(None).unwrap().into_iter().map(|issue| issue.key).collect();
    assert_eq!(keys, ["GH-7"]);
    assert_eq!(server.calls(), ["GET /repos/acme/issues/issues?per_page=100&state=open"]);

    let as_pairs = |status| list_query(status).into_iter().map(|(name, value)| format!("{name}={value}")).collect::<Vec<_>>();
    assert_eq!(as_pairs(Some("Closed")), ["per_page=100", "state=closed"]);
    assert_eq!(as_pairs(Some("needs info")), ["per_page=100", "state=open", "labels=needs info"]);
}

#[test]
fn transition_sets_open_or_closed_and_otherwise_adds_a_label() {
    let server = MockServer::start(vec![
        route("PATCH", "/repos/acme/issues/issues/7", 200, json!({ "number": 7 })),
        // The clarification label isn't on the issue: GitHub's 404 is fine.
        route("DELETE", "/repos/acme/issues/issues/7/labels/needs%20info", 404, json!({ "message": "Label does not exist" })),
        route("POST", "/repos/acme/issues/issues/7/labels", 200, json!([])),
    ]);
    let github = client(&server);
    github.transition("GH-7", "Closed").unwrap();
    github.transition("GH-7", "needs info").unwrap();
    assert_eq!(
        server.calls(),
        ["PATCH /repos/acme/issues/issues/7", "DELETE /repos/acme/issues/issues/7/labels/needs%20info", "POST /repos/acme/issues/issues/7/labels"]
    );
    let requests = server.requests();
    assert_eq!(requests[0].json(), json!({ "state": "closed" }));
    assert_eq!(requests[2].json(), json!({ "labels": ["needs info"] }));
}

#[test]
fn create_returns_a_gh_key_and_refuses_issue_types() {
    let server = MockServer::start(vec![route("POST", "/repos/acme/issues/issues", 201, json!({ "number": 9 }))]);
    let labels = vec!["backend".to_owned()];
    let issue = NewIssue { summary: "Boost", body: "Two lines.", issue_type: None, labels: &labels, status: None };
    assert_eq!(client(&server).create(&issue).unwrap(), "GH-9");
    assert_eq!(server.requests()[0].json(), json!({ "title": "Boost", "body": "Two lines.", "labels": ["backend"] }));
    assert!(client(&server).create(&NewIssue { issue_type: Some("Bug"), ..issue }).is_err());
}

#[test]
fn doctor_refuses_a_repo_with_issues_turned_off() {
    let server = MockServer::start(vec![
        route("GET", "/user", 200, json!({ "login": "priya" })),
        route("GET", "/repos/acme/issues", 200, json!({ "full_name": "acme/issues", "has_issues": false })),
    ]);
    assert!(client(&server).doctor().unwrap_err().to_string().contains("has issues turned off"));
}

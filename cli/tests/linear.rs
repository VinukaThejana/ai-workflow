//! The Linear client against a local mock GraphQL endpoint.

mod support;

use aiwf::schema::Linear;
use aiwf::tracker::linear::{LinearClient, list_filter};
use aiwf::tracker::{IssueTracker, NewIssue};
use serde_json::json;
use support::{MockServer, Route};

fn config() -> Linear {
    serde_norway::from_str("team: ENG\ndefaultState: Backlog\nclarificationState: Needs info\n").unwrap()
}

/// A GraphQL answer for requests whose body contains `marker`.
fn answer(marker: &'static str, data: serde_json::Value) -> Route {
    Route { method: "POST", path: "/".to_owned(), body_contains: marker, status: 200, body: json!({ "data": data }).to_string() }
}

fn team() -> Route {
    answer(
        "teams(filter",
        json!({
            "teams": { "nodes": [{ "id": "team-1", "name": "Engineering",
                "states": { "nodes": [{ "id": "st-backlog", "name": "Backlog" }, { "id": "st-info", "name": "Needs info" }] },
                "labels": { "nodes": [{ "id": "lb-backend", "name": "Backend" }] } }] },
            "issueLabels": { "nodes": [{ "id": "lb-bug", "name": "Bug" }] },
        }),
    )
}

fn client(server: &MockServer, token: &str) -> LinearClient {
    LinearClient::new(&format!("{}/", server.url), token, config())
}

#[test]
fn personal_keys_are_sent_as_is_and_oauth_tokens_as_bearer() {
    let server = MockServer::start(vec![answer("viewer", json!({ "viewer": { "name": "Priya" } })), team()]);
    assert_eq!(client(&server, "lin_api_abc").doctor().unwrap(), "signed in as Priya; team ENG (Engineering)");
    client(&server, "oauth-xyz").doctor().unwrap();
    let auth: Vec<String> = server.requests().iter().filter_map(|request| request.authorization.clone()).collect();
    assert_eq!(auth, ["lin_api_abc", "lin_api_abc", "Bearer oauth-xyz", "Bearer oauth-xyz"]);
}

#[test]
fn graphql_errors_fail_even_with_a_200() {
    let server = MockServer::start(vec![Route {
        method: "POST",
        path: "/".to_owned(),
        body_contains: "",
        status: 200,
        body: json!({ "errors": [{ "message": "Authentication required" }] }).to_string(),
    }]);
    assert_eq!(client(&server, "lin_api_x").doctor().unwrap_err().to_string(), "Linear refused the request: Authentication required");
}

#[test]
fn show_reads_state_labels_and_comments_oldest_first() {
    let server = MockServer::start(vec![answer(
        "comments(first",
        json!({ "issue": {
            "identifier": "ENG-12", "title": "Evening boost", "description": "After 6pm.", "url": "https://linear.app/acme/issue/ENG-12",
            "state": { "name": "Backlog" }, "labels": { "nodes": [{ "name": "Backend" }] },
            "comments": { "nodes": [
                { "body": "Second", "createdAt": "2026-12-02T09:00:00.000Z", "user": { "name": "Sam" } },
                { "body": "First", "createdAt": "2026-12-01T09:00:00.000Z", "user": null },
            ] },
        } }),
    )]);
    let view = client(&server, "lin_api_x").show("ENG-12").unwrap();
    assert_eq!((view.status.as_str(), view.labels.as_slice(), view.url.as_deref()), ("Backlog", &["Backend".to_owned()][..], Some("https://linear.app/acme/issue/ENG-12")));
    let bodies: Vec<(&str, &str)> = view.comments.iter().map(|comment| (comment.author.as_str(), comment.body.as_str())).collect();
    assert_eq!(bodies, [("someone", "First"), ("Sam", "Second")]);
    assert_eq!(server.requests()[0].json()["variables"], json!({ "id": "ENG-12" }));
}

#[test]
fn list_filters_by_team_and_optionally_by_state() {
    assert_eq!(list_filter("ENG", None), json!({ "team": { "key": { "eq": "ENG" } } }));
    assert_eq!(
        list_filter("ENG", Some("needs info")),
        json!({ "team": { "key": { "eq": "ENG" } }, "state": { "name": { "eqIgnoreCase": "needs info" } } })
    );
}

#[test]
fn transition_resolves_the_state_in_the_issues_team() {
    let server = MockServer::start(vec![
        answer("issueUpdate", json!({ "issueUpdate": { "success": true } })),
        answer("team { states", json!({ "issue": { "id": "uuid-12", "team": { "states": { "nodes": [{ "id": "st-info", "name": "Needs info" }] } } } })),
    ]);
    client(&server, "lin_api_x").transition("ENG-12", "NEEDS INFO").unwrap();
    assert_eq!(server.requests()[1].json()["variables"], json!({ "id": "uuid-12", "input": { "stateId": "st-info" } }));
}

#[test]
fn comment_and_create_use_internal_ids_and_resolved_labels() {
    let server = MockServer::start(vec![
        answer("commentCreate", json!({ "commentCreate": { "success": true } })),
        answer("issueCreate", json!({ "issueCreate": { "success": true, "issue": { "identifier": "ENG-13" } } })),
        answer("issue(id: $id) { id }", json!({ "issue": { "id": "uuid-12" } })),
        team(),
    ]);
    let linear = client(&server, "lin_api_x");
    linear.comment("ENG-12", "Ready for review").unwrap();
    assert_eq!(server.requests()[1].json()["variables"], json!({ "input": { "issueId": "uuid-12", "body": "Ready for review" } }));

    let labels = vec!["backend".to_owned(), "BUG".to_owned()];
    let issue = NewIssue { summary: "Boost", body: "Two lines.", issue_type: None, labels: &labels, status: None };
    assert_eq!(linear.create(&issue).unwrap(), "ENG-13");
    assert_eq!(
        server.requests()[3].json()["variables"]["input"],
        json!({ "teamId": "team-1", "title": "Boost", "description": "Two lines.", "stateId": "st-backlog", "labelIds": ["lb-backend", "lb-bug"] })
    );

    let unknown = vec!["frontend".to_owned()];
    let error = linear.create(&NewIssue { labels: &unknown, ..issue }).unwrap_err().to_string();
    assert_eq!(error, "no label in the team or workspace named 'frontend' (available: Backend, Bug)");
}

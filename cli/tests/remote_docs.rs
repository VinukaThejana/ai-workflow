//! Mock HTTP integration tests for the Jira, Confluence, Linear and GitHub Issues docs stores.

mod support;

use aiwf::docs_store::confluence::ConfluenceDocsClient;
use aiwf::docs_store::github::GitHubDocsClient;
use aiwf::docs_store::jira::JiraDocsClient;
use aiwf::docs_store::linear::LinearDocsClient;
use aiwf::docs_store::local::Collection;
use aiwf::docs_store::{DocsBackend, NewDoc, RemoteDoc};
use aiwf::schema::{ConfluenceDocs, DocsConfig, GitHubDocs, JiraDocs, LinearDocs, WorkflowConfig};
use serde_json::json;
use support::{MockServer, Route, route};

fn load_docs(docs_yaml: &str) -> DocsConfig {
    let yaml = format!(
        "project: acme\nworkspace: /ws\n{docs_yaml}repos: [{{ name: a, remote: r, baseBranch: main, language: go }}]\nlayers: [{{ id: api, name: API, repos: [a], contract: c, surface: s }}]\n"
    );
    let config: WorkflowConfig = serde_norway::from_str(&yaml).unwrap();
    config.docs
}

fn jira_cfg(extra: &str) -> JiraDocs {
    match load_docs(&format!(
        "docs:\n  store: jira\n  site: acme.atlassian.net\n  project: DOCS\n  approvedLabel: aiwf-approved\n  draftLabel: aiwf-draft\n{extra}"
    )) {
        DocsConfig::Jira(cfg) => cfg,
        _ => unreachable!(),
    }
}

fn confluence_cfg(extra: &str) -> ConfluenceDocs {
    match load_docs(&format!(
        "docs:\n  store: confluence\n  site: acme.atlassian.net\n  space: DOCS\n  approvedLabel: aiwf-approved\n  draftLabel: aiwf-draft\n{extra}"
    )) {
        DocsConfig::Confluence(cfg) => cfg,
        _ => unreachable!(),
    }
}

fn linear_cfg(extra: &str) -> LinearDocs {
    match load_docs(&format!(
        "docs:\n  store: linear\n  team: ENG\n  approvedLabel: aiwf-approved\n  draftLabel: aiwf-draft\n{extra}"
    )) {
        DocsConfig::Linear(cfg) => cfg,
        _ => unreachable!(),
    }
}

fn github_cfg(extra: &str) -> GitHubDocs {
    match load_docs(&format!(
        "docs:\n  store: github\n  repo: acme/docs\n  approvedLabel: aiwf-approved\n  draftLabel: aiwf-draft\n{extra}"
    )) {
        DocsConfig::GitHub(cfg) => cfg,
        _ => unreachable!(),
    }
}

// ---------------------------------------------------------------- Jira docs

#[test]
fn jira_docs_round_trips_markdown_and_enforces_self_approval() {
    let md = "---\narea: billing\ntitle: Billing\nstatus: draft\n---\n# Body\n\n<!-- aiwf:path=prds/billing/prd.md -->\n";
    let adf = json!({
        "type": "doc", "version": 1,
        "content": [{ "type": "codeBlock", "attrs": { "language": "markdown" }, "content": [{ "type": "text", "text": md }] }]
    });
    let issue = json!({
        "key": "DOCS-7",
        "fields": { "summary": "PRD · Billing", "labels": ["aiwf-doc", "aiwf-approved"], "description": adf }
    });
    let server = MockServer::start(vec![
        route("GET", "/rest/api/3/myself", 200, json!({ "accountId": "acc-me", "displayName": "Eng" })),
        route("GET", "/rest/api/3/project/DOCS", 200, json!({ "key": "DOCS", "name": "Acme Docs" })),
        route("GET", "/rest/api/3/search/jql", 200, json!({ "issues": [issue] })),
        route("POST", "/rest/api/3/issue", 201, json!({ "key": "DOCS-8" })),
        route("PUT", "/rest/api/3/issue/DOCS-7", 204, json!(null)),
        route("POST", "/rest/api/3/issue/DOCS-7/comment", 201, json!({ "id": "1" })),
        route("GET", "/rest/api/3/issue/DOCS-7/changelog", 200, json!({
            "values": [{
                "author": { "accountId": "acc-me" },
                "items": [{ "field": "labels", "fromString": "aiwf-doc", "toString": "aiwf-doc aiwf-approved" }]
            }]
        })),
        route("GET", "/rest/api/3/issue/DOCS-404", 404, json!({ "message": "not found" })),
    ]);

    let client = JiraDocsClient::new(&server.url, "eng@acme.com", "tok", "DOCS".into(), "Task".into(), jira_cfg(""));
    assert!(client.doctor().unwrap().contains("project DOCS (Acme Docs)"));

    let listed = client.list().unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!((listed[0].key.as_str(), listed[0].body.as_str(), listed[0].approved), ("DOCS-7", md, true));

    let created = client
        .create(&NewDoc { path: "prds/billing/prd.md", collection: Collection::Prds, title: "PRD · Billing", body: md, parent: None })
        .unwrap();
    assert_eq!(created.id, "DOCS-8");
    let post = server.requests().into_iter().find(|r| r.method == "POST" && r.target == "/rest/api/3/issue").unwrap().json();
    assert_eq!(post["fields"]["labels"], json!(["aiwf-doc", "aiwf-prd", "aiwf-draft"]));

    client.update("DOCS-7", None, "PRD · Billing", md).unwrap();
    client.mark_draft(&listed[0]).unwrap();
    client.comment("DOCS-7", "updated").unwrap();

    let problem = client.approval_problem(&listed[0]).unwrap().unwrap();
    assert!(problem.contains("your own Jira account (Eng)"), "{problem}");
    assert!(client.fetch("DOCS-404").unwrap().is_none());

    let allowed = JiraDocsClient::new(&server.url, "eng@acme.com", "tok", "DOCS".into(), "Task".into(), jira_cfg("  allowSelfApproval: true\n"));
    assert_eq!(allowed.approval_problem(&listed[0]).unwrap(), None);
}

// ---------------------------------------------------------------- Confluence docs

#[test]
fn confluence_docs_lists_creates_updates_and_marks_draft() {
    let md = "# Arch\n\n<!-- aiwf:path=ARCHITECTURE.md -->\n";
    let adf_str = serde_json::to_string(&json!({
        "type": "doc", "version": 1,
        "content": [{ "type": "codeBlock", "attrs": { "language": "markdown" }, "content": [{ "type": "text", "text": md }] }]
    }))
    .unwrap();
    let page = json!({
        "id": "101", "status": "current", "title": "Architecture", "version": { "number": 2 },
        "body": { "atlas_doc_format": { "value": adf_str } }
    });
    let server = MockServer::start(vec![
        route("GET", "/wiki/rest/api/user/current", 200, json!({ "accountId": "acc-me", "displayName": "Eng" })),
        route("GET", "/wiki/api/v2/spaces", 200, json!({ "results": [{ "id": "sp-1", "key": "DOCS", "name": "Acme Docs" }] })),
        route("GET", "/wiki/api/v2/spaces/sp-1/pages", 200, json!({ "results": [page] })),
        route("GET", "/wiki/api/v2/pages/101/labels", 200, json!({ "results": [{ "name": "aiwf-approved", "ownerId": "acc-reviewer" }] })),
        route("POST", "/wiki/api/v2/pages", 200, json!({ "id": "102" })),
        route("POST", "/wiki/rest/api/content/102/label", 200, json!({})),
        route("GET", "/wiki/api/v2/pages/101", 200, page),
        route("PUT", "/wiki/api/v2/pages/101", 200, json!({ "id": "101" })),
        route("DELETE", "/wiki/rest/api/content/101/label/aiwf-approved", 204, json!(null)),
        route("POST", "/wiki/rest/api/content/101/label", 200, json!({})),
        route("POST", "/wiki/api/v2/footer-comments", 201, json!({ "id": "c1" })),
    ]);

    let client = ConfluenceDocsClient::new(&server.url, "eng@acme.com", "tok", confluence_cfg(""));
    assert!(client.doctor().unwrap().contains("space DOCS (Acme Docs)"));

    let listed = client.list().unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!((listed[0].id.as_str(), listed[0].body.as_str(), listed[0].approved), ("101", md, true));
    assert_eq!(client.approval_problem(&listed[0]).unwrap(), None);

    let created = client
        .create(&NewDoc { path: "ARCHITECTURE.md", collection: Collection::Architecture, title: "Architecture", body: md, parent: None })
        .unwrap();
    assert_eq!(created.id, "102");

    client.update("101", None, "Architecture", md).unwrap();
    let put = server.requests().into_iter().find(|r| r.method == "PUT" && r.target == "/wiki/api/v2/pages/101").unwrap().json();
    assert_eq!(put["version"]["number"], 3);

    client.mark_draft(&listed[0]).unwrap();
    client.comment("101", "updated").unwrap();
}

// ---------------------------------------------------------------- Linear docs

#[test]
fn linear_docs_lists_creates_with_parent_and_checks_self_approval() {
    let gql = |marker: &'static str, data: serde_json::Value| Route {
        method: "POST",
        path: "/".to_owned(),
        body_contains: marker,
        status: 200,
        body: json!({ "data": data }).to_string(),
    };
    let md = "# Spec\n\n<!-- aiwf:path=specs/ENG-1-x/spec.md -->\n";
    let server = MockServer::start(vec![
        gql("viewer", json!({ "viewer": { "id": "u-me", "name": "Eng" } })),
        gql(
            "teams(filter",
            json!({
                "teams": { "nodes": [{
                    "id": "t-1", "name": "Engineering",
                    "states": { "nodes": [{ "id": "st-1", "name": "Backlog" }] },
                    "labels": { "nodes": [
                        { "id": "l-doc", "name": "aiwf-doc" },
                        { "id": "l-app", "name": "aiwf-approved" },
                        { "id": "l-dft", "name": "aiwf-draft" }
                    ] }
                }] },
                "issueLabels": { "nodes": [] }
            }),
        ),
        gql(
            "issues(first",
            json!({ "issues": { "nodes": [{
                "id": "iss-1", "identifier": "ENG-9", "title": "Spec · ENG-1 · X", "description": md,
                "labels": { "nodes": [{ "id": "l-doc", "name": "aiwf-doc" }, { "id": "l-app", "name": "aiwf-approved" }] }
            }] } }),
        ),
        gql(
            "history(first",
            json!({ "issue": { "history": { "nodes": [{ "addedLabelIds": ["l-app"], "actor": { "id": "u-me", "name": "Eng" } }] } } }),
        ),
        gql("issueCreate", json!({ "issueCreate": { "success": true, "issue": { "id": "iss-2" } } })),
    ]);

    let client = LinearDocsClient::new(&format!("{}/", server.url), "lin_api_test", "ENG".into(), linear_cfg(""));
    assert!(client.doctor().unwrap().contains("team ENG (Engineering)"));

    let listed = client.list().unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!((listed[0].key.as_str(), listed[0].approved), ("ENG-9", true));

    let problem = client.approval_problem(&listed[0]).unwrap().unwrap();
    assert!(problem.contains("your own Linear account (Eng)"), "{problem}");

    let created = client
        .create(&NewDoc { path: "specs/ENG-1-x/tickets/01-api.md", collection: Collection::Tickets, title: "Ticket", body: md, parent: Some("iss-1") })
        .unwrap();
    assert_eq!(created.id, "iss-2");
    let create_req = server.requests().last().unwrap().json();
    assert_eq!(create_req["variables"]["input"]["parentId"], "iss-1");
}

// ---------------------------------------------------------------- GitHub Issues docs

#[test]
fn github_docs_skips_prs_updates_labels_and_checks_self_approval() {
    let md = "# PRD\n\n<!-- aiwf:path=prds/pay/prd.md -->\n";
    let server = MockServer::start(vec![
        route("GET", "/user", 200, json!({ "login": "octocat" })),
        route("GET", "/repos/acme/docs", 200, json!({ "full_name": "acme/docs", "has_issues": true })),
        route("GET", "/repos/acme/docs/issues", 200, json!([
            { "number": 42, "title": "PRD · Pay", "body": md, "state": "open", "labels": [{ "name": "aiwf-doc" }, { "name": "aiwf-approved" }] },
            { "number": 43, "title": "A PR", "body": "", "state": "open", "pull_request": {}, "labels": [{ "name": "aiwf-doc" }] }
        ])),
        route("GET", "/repos/acme/docs/issues/42/events", 200, json!([
            { "event": "labeled", "label": { "name": "aiwf-approved" }, "actor": { "login": "octocat" } }
        ])),
        route("POST", "/repos/acme/docs/issues", 201, json!({ "number": 44 })),
        route("PATCH", "/repos/acme/docs/issues/42", 200, json!({ "number": 42 })),
        route("DELETE", "/repos/acme/docs/issues/42/labels/aiwf-approved", 200, json!([])),
        route("POST", "/repos/acme/docs/issues/42/labels", 200, json!([])),
        route("POST", "/repos/acme/docs/issues/42/comments", 201, json!({ "id": 1 })),
        route("GET", "/repos/acme/docs/issues/99", 200, json!({ "number": 99, "state": "closed" })),
    ]);

    let client = GitHubDocsClient::new(&server.url, "ghp_tok", "acme/docs".into(), github_cfg(""));
    assert!(client.doctor().unwrap().contains("repo acme/docs as octocat"));

    let listed = client.list().unwrap();
    assert_eq!(listed.len(), 1, "pull requests are filtered out");
    assert_eq!((listed[0].id.as_str(), listed[0].key.as_str(), listed[0].approved), ("42", "GH-42", true));

    let problem = client.approval_problem(&listed[0]).unwrap().unwrap();
    assert!(problem.contains("your own GitHub account (octocat)"), "{problem}");

    let created = client
        .create(&NewDoc { path: "prds/pay/prd.md", collection: Collection::Prds, title: "PRD · Pay", body: md, parent: None })
        .unwrap();
    assert_eq!(created.id, "44");

    client.update("42", None, "PRD · Pay", md).unwrap();
    client.mark_draft(&listed[0]).unwrap();
    client.comment("42", "updated").unwrap();
    assert!(client.fetch("99").unwrap().is_none(), "closed issue is treated as gone");
    assert_eq!(RemoteDoc { id: "42".into(), key: "GH-42".into(), title: "t".into(), body: "b".into(), approved: true, revision: None }.key, "GH-42");
}

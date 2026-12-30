//! The Kan client against a local mock, with response shapes from Kan's OpenAPI DTOs.

mod support;

use aiwf::schema::Kan;
use aiwf::tracker::kan::KanClient;
use aiwf::tracker::{IssueTracker, NewIssue, render_issue};
use serde_json::json;
use support::{MockServer, route};

const BOARD: &str = "u53izm228xhr";
const CARD: &str = "c4rd00000001";

fn config() -> Kan {
    serde_norway::from_str(&format!(
        "site: https://hasthiya-kan.vercel.app\nboard: {BOARD}\ndefaultList: Backlog\nclarificationList: Clarification\n"
    ))
    .unwrap()
}

fn client(server: &MockServer) -> KanClient {
    KanClient::new(&server.url, "kan_secret", config())
}

/// `GET /boards/{id}`: lists (with their cards, which the client ignores) and labels.
fn board() -> serde_json::Value {
    json!({
        "publicId": BOARD, "name": "Work", "slug": "work",
        "labels": [{ "publicId": "lbl000backend", "name": "Backend", "colourCode": null }, { "publicId": "lbl0000mobile", "name": "mobile", "colourCode": null }],
        "lists": [
            { "publicId": "list0backlog", "name": "Backlog", "index": 0, "category": "backlog", "cards": [] },
            { "publicId": "list00clarif", "name": "Clarification", "index": 1, "category": "unstarted", "cards": [] },
        ],
    })
}

/// `GET /cards/{id}`: the card, in Backlog, carrying its board's lists.
fn card() -> serde_json::Value {
    json!({
        "publicId": CARD, "title": "Evening boost", "description": "Riders earn more after 6pm.",
        "labels": [{ "publicId": "lbl000backend", "name": "Backend", "colourCode": null }],
        "list": { "publicId": "list0backlog", "name": "Backlog", "category": "backlog",
                  "board": { "publicId": BOARD, "name": "Work", "labels": [], "milestones": [],
                             "workspace": { "publicId": "ws0000000001", "cardPrefix": "WORK" },
                             "lists": [{ "publicId": "list0backlog", "name": "Backlog", "category": "backlog" },
                                       { "publicId": "list00clarif", "name": "Clarification", "category": "unstarted" }] } },
    })
}

#[test]
fn show_reads_the_card_and_its_comments_from_the_activity_feed() {
    // Newest first, as requested; one comment appears twice (added, then edited).
    let activities = json!({ "results": [
        { "publicId": "act000000004", "type": "card.updated.comment.updated", "createdAt": "2026-12-03T10:00:00.000Z",
          "user": { "id": "u1", "name": "Priya" }, "comment": { "publicId": "cmt000000002", "comment": "Cap at 2x? (edited)", "createdBy": "u1" } },
        { "publicId": "act000000003", "type": "card.updated.list", "createdAt": "2026-12-02T10:00:00.000Z",
          "user": { "id": "u1", "name": "Priya" }, "comment": null },
        { "publicId": "act000000002", "type": "card.updated.comment.added", "createdAt": "2026-12-02T09:00:00.000Z",
          "user": { "id": "u1", "name": "Priya" }, "comment": { "publicId": "cmt000000002", "comment": "Cap at 2x?", "createdBy": "u1" } },
        { "publicId": "act000000001", "type": "card.updated.comment.added", "createdAt": "2026-12-01T09:00:00.000Z",
          "user": null, "comment": { "publicId": "cmt000000001", "comment": "Which riders?", "createdBy": null } },
    ], "nextCursor": null });
    let server = MockServer::start(vec![
        route("GET", &format!("/cards/{CARD}"), 200, card()),
        route("GET", &format!("/cards/{CARD}/activities"), 200, activities),
    ]);

    let view = client(&server).show(CARD).unwrap();
    let rendered = render_issue(&view, "list");
    assert_eq!(
        rendered,
        format!(
            "# {CARD}: Evening boost\n\nList: Backlog · Labels: Backend\n\n## Description\n\nRiders earn more after 6pm.\n\n## Comments\n\n**someone** (2026-12-01):\n\nWhich riders?\n\n**Priya** (2026-12-03):\n\nCap at 2x? (edited)\n"
        )
    );
    assert_eq!(server.calls()[1], format!("GET /cards/{CARD}/activities?limit=100&order=newest"));
    assert!(server.requests().iter().all(|request| request.authorization.as_deref() == Some("Bearer kan_secret")));
}

#[test]
fn list_resolves_the_list_name_on_the_board_and_filters_by_its_id() {
    let cards = json!({ "results": [
        { "publicId": CARD, "title": "Evening | boost", "list": { "publicId": "list00clarif", "name": "Clarification", "category": "unstarted" },
          "labels": [{ "publicId": "lbl000backend", "name": "Backend", "colourCode": null }], "members": [] },
    ], "total": 1 });
    let server = MockServer::start(vec![
        route("GET", &format!("/boards/{BOARD}"), 200, board()),
        route("GET", &format!("/boards/{BOARD}/cards"), 200, cards),
    ]);

    let issues = client(&server).list(Some("clarification")).unwrap();
    assert_eq!(server.calls(), [format!("GET /boards/{BOARD}"), format!("GET /boards/{BOARD}/cards?limit=500&listPublicIds=list00clarif")]);
    assert_eq!(
        aiwf::tracker::render_list(&issues, "list"),
        format!("| Key | Title | List | Labels |\n|---|---|---|---|\n| {CARD} | Evening \\| boost | Clarification | Backend |\n")
    );

    let error = client(&server).list(Some("Done")).unwrap_err().to_string();
    assert_eq!(error, "no list on the board named 'Done' (available: Backlog, Clarification)");
}

#[test]
fn transition_moves_the_card_to_the_named_list_of_its_own_board() {
    let server = MockServer::start(vec![
        route("GET", &format!("/cards/{CARD}"), 200, card()),
        route("PATCH", &format!("/cards/{CARD}"), 200, card()),
    ]);
    client(&server).transition(CARD, "CLARIFICATION").unwrap();
    let patch = server.requests().into_iter().find(|request| request.method == "PATCH").unwrap();
    assert_eq!(patch.json(), json!({ "listPublicId": "list00clarif" }));

    let error = client(&server).transition(CARD, "Done").unwrap_err().to_string();
    assert!(error.contains("no list on the card's board named 'Done'"), "{error}");
}

#[test]
fn comment_posts_the_markdown_as_is() {
    let server = MockServer::start(vec![route(
        "POST",
        &format!("/cards/{CARD}/comments"),
        201,
        json!({ "publicId": "cmt000000009", "comment": "x", "createdBy": "u1" }),
    )]);
    client(&server).comment(CARD, "## Open questions\n\n- **Q-1**").unwrap();
    assert_eq!(server.requests()[0].json(), json!({ "comment": "## Open questions\n\n- **Q-1**" }));
}

#[test]
fn create_puts_the_card_in_the_default_list_with_the_board_labels_it_names() {
    let server = MockServer::start(vec![
        route("GET", &format!("/boards/{BOARD}"), 200, board()),
        route("POST", "/cards", 201, card()),
    ]);
    let labels = vec!["backend".to_owned(), "Mobile".to_owned()];
    let issue = NewIssue { summary: "Evening boost", body: "Two lines.", issue_type: None, labels: &labels, status: None };
    assert_eq!(client(&server).create(&issue).unwrap(), CARD);
    let post = server.requests().into_iter().find(|request| request.method == "POST").unwrap();
    assert_eq!(
        post.json(),
        json!({ "title": "Evening boost", "description": "Two lines.", "listPublicId": "list0backlog",
                "labelPublicIds": ["lbl000backend", "lbl0000mobile"], "memberPublicIds": [], "position": "end" })
    );

    // --status picks another list.
    let elsewhere = NewIssue { status: Some("Clarification"), labels: &[], ..issue };
    client(&server).create(&elsewhere).unwrap();
    let post = server.requests().into_iter().filter(|request| request.method == "POST").nth(1).unwrap();
    assert_eq!(post.json()["listPublicId"], "list00clarif");
}

#[test]
fn create_refuses_unknown_labels_and_issue_types_before_writing() {
    let server = MockServer::start(vec![route("GET", &format!("/boards/{BOARD}"), 200, board())]);
    let labels = vec!["frontend".to_owned()];
    let issue = NewIssue { summary: "s", body: "b", issue_type: None, labels: &labels, status: None };
    let error = client(&server).create(&issue).unwrap_err().to_string();
    assert_eq!(error, "no label on the board named 'frontend' (available: Backend, mobile)");

    let typed = NewIssue { issue_type: Some("Bug"), labels: &[], ..issue };
    assert!(client(&server).create(&typed).unwrap_err().to_string().contains("Kan cards have no issue type"));
    assert!(server.requests().iter().all(|request| request.method == "GET"), "nothing written: {:?}", server.calls());
}

#[test]
fn doctor_checks_the_token_the_board_and_both_configured_lists() {
    let server = MockServer::start(vec![
        route("GET", "/users/me", 200, json!({ "id": "u1", "email": "priya@example.com", "name": null, "image": null, "hasPassword": true, "hasMagicLinkAccount": false, "apiKey": null })),
        route("GET", &format!("/boards/{BOARD}"), 200, board()),
    ]);
    assert_eq!(client(&server).doctor().unwrap(), "signed in to hasthiya-kan.vercel.app as priya@example.com; board 'Work' (2 lists)");

    let renamed = Kan { clarification_list: "Waiting".to_owned().try_into().unwrap(), ..config() };
    let error = KanClient::new(&server.url, "kan_secret", renamed).doctor().unwrap_err().to_string();
    assert!(error.contains("for kan.clarificationList named 'Waiting'"), "{error}");
}

#[test]
fn kan_errors_carry_its_message() {
    let server = MockServer::start(vec![route(
        "GET",
        "/users/me",
        401,
        json!({ "statusCode": 401, "code": "unauthorized", "message": "Invalid API key" }),
    )]);
    assert_eq!(client(&server).doctor().unwrap_err().to_string(), "Kan answered 401 for GET /users/me: Invalid API key");
}

/// A board in workspace `BET`, holding card #7 (`CARD`) in Backlog.
fn numbered_board() -> serde_json::Value {
    let mut board = board();
    board["workspace"] = json!({ "publicId": "ws0000000001", "cardPrefix": "bet" });
    board["lists"][0]["cards"] = json!([{ "publicId": CARD, "cardNumber": 7, "title": "Evening boost" }]);
    board
}

#[test]
fn card_keys_like_bet_7_resolve_on_the_board_and_show_as_the_friendly_key() {
    let mut numbered = card();
    numbered["cardNumber"] = json!(7);
    numbered["list"]["board"]["workspace"]["cardPrefix"] = json!("BET");
    let server = MockServer::start(vec![
        route("GET", &format!("/boards/{BOARD}"), 200, numbered_board()),
        route("GET", &format!("/cards/{CARD}"), 200, numbered),
        route("GET", &format!("/cards/{CARD}/activities"), 200, json!({ "results": [], "nextCursor": null })),
    ]);
    let kan = client(&server);
    assert_eq!(kan.resolve("bet-7").unwrap(), CARD, "any case");
    assert_eq!(kan.resolve(CARD).unwrap(), CARD, "a public id passes through");

    let rendered = render_issue(&kan.show("BET-7").unwrap(), "list");
    assert!(rendered.starts_with(&format!("# BET-7: Evening boost\n\nId: {CARD} · List: Backlog")), "{rendered}");

    assert_eq!(kan.resolve("BET-8").unwrap_err().to_string(), "no card BET-8 on board 'Work'");
    assert_eq!(kan.resolve("ACME-7").unwrap_err().to_string(), "'ACME-7' isn't on board 'Work': its cards are numbered BET-n");
    assert!(kan.resolve("DRAFT-3").unwrap_err().to_string().starts_with("'DRAFT-3' isn't a Kan key"));
}

#[test]
fn list_and_create_give_friendly_keys_when_the_workspace_has_a_prefix() {
    let cards = json!({ "results": [
        { "publicId": CARD, "cardNumber": 7, "title": "Evening boost", "list": { "publicId": "list0backlog", "name": "Backlog" }, "labels": [] },
        { "publicId": "c4rd00000002", "title": "No number", "list": { "publicId": "list0backlog", "name": "Backlog" }, "labels": [] },
    ], "total": 2 });
    let mut created = card();
    created["cardNumber"] = json!(12);
    created["list"]["board"]["workspace"]["cardPrefix"] = json!("BET");
    let server = MockServer::start(vec![
        route("GET", &format!("/boards/{BOARD}"), 200, numbered_board()),
        route("GET", &format!("/boards/{BOARD}/cards"), 200, cards),
        route("POST", "/cards", 201, created),
    ]);
    let keys: Vec<String> = client(&server).list(None).unwrap().into_iter().map(|issue| issue.key).collect();
    assert_eq!(keys, ["BET-7", "c4rd00000002"]);

    let issue = NewIssue { summary: "Evening boost", body: "b", issue_type: None, labels: &[], status: None };
    assert_eq!(client(&server).create(&issue).unwrap(), "BET-12");
}

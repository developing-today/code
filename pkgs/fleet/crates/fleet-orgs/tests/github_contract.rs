#![allow(clippy::unwrap_used, clippy::expect_used)]

use fleet_orgs::github::{GITHUB_API, collect_pages, parse_app, parse_installation};
use serde_json::json;

#[test]
fn github_pagination_and_parsers() {
    assert_eq!(GITHUB_API, "https://api.github.com");

    let mut calls = 0usize;
    let items = collect_pages("https://api.github.com/page1", |url| {
        calls += 1;
        if url.ends_with("page1") {
            Ok((
                json!([{"id": 1}]),
                Some("https://api.github.com/page2".to_owned()),
            ))
        } else {
            Ok((json!([{"id": 2}]), None))
        }
    })
    .unwrap();
    assert_eq!(calls, 2);
    assert_eq!(items.len(), 2);

    let app_json = json!({
        "slug": "fleet-app",
        "id": 42,
        "name": "Fleet App",
        "owner": { "login": "developing-today" },
        "permissions": { "issues": "write" },
        "events": ["issues"]
    });
    let app = parse_app(&app_json).unwrap();
    assert_eq!(app.slug, "fleet-app");
    assert_eq!(app.app_id, 42);

    let inst_json = json!({
        "id": 999,
        "account": { "login": "developing-today", "type": "Organization" },
        "repository_selection": "all",
        "permissions": { "issues": "write" }
    });
    let inst = parse_installation(&inst_json).unwrap();
    assert_eq!(inst.installation_id, 999);
    assert_eq!(inst.account_login, "developing-today");
}

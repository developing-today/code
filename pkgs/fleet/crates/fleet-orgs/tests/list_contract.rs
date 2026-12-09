#![allow(clippy::unwrap_used, clippy::expect_used)]

use fleet_orgs::list::{
    Entry, Filter, Registry, filter, parse_permission, render_json, render_table, rfc3339,
};

#[test]
fn list_permission_parsing_filtering_and_rendering() {
    assert_eq!(
        parse_permission("issues:write").unwrap(),
        ("issues".to_owned(), Some("write".to_owned()))
    );
    assert_eq!(
        parse_permission("contents").unwrap(),
        ("contents".to_owned(), None)
    );
    assert!(parse_permission("").is_err());

    assert_eq!(rfc3339(0), "1970-01-01T00:00:00Z");

    let entries = vec![
        Entry {
            org: "org-a".to_owned(),
            app: "app-1".to_owned(),
            installation_id: 10,
            repository_selection: "all".to_owned(),
            permissions: vec![("issues".to_owned(), "write".to_owned())],
        },
        Entry {
            org: "org-b".to_owned(),
            app: "app-2".to_owned(),
            installation_id: 20,
            repository_selection: "selected".to_owned(),
            permissions: vec![("contents".to_owned(), "read".to_owned())],
        },
    ];
    let reg = Registry {
        last_sync: Some(1_700_000_000),
        entries: entries.clone(),
    };

    let filtered = filter(
        &entries,
        &Filter {
            app: Some("app-1".to_owned()),
            org: None,
            permission: Some(("issues".to_owned(), Some("write".to_owned()))),
        },
    );
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].org, "org-a");

    let table = render_table(&reg, &filtered);
    assert!(table.contains("org-a"));
    let json = render_json(&reg, &filtered);
    assert!(json.is_object());
}

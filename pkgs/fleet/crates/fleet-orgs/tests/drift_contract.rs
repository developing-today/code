#![allow(clippy::unwrap_used, clippy::expect_used)]

use fleet_orgs::drift::{compare, render_json, render_text};
use fleet_orgs::sync::{AppMeta, Installation};
use serde_json::json;

#[test]
fn drift_compare_and_render_formats() {
    let app = AppMeta {
        slug: "fleet-bot".to_owned(),
        app_id: 101,
        name: "Fleet Bot".to_owned(),
        owner: "developing-today".to_owned(),
        permissions: json!({"contents": "read", "issues": "write"}),
        events: json!([]),
    };

    let matching = Installation {
        installation_id: 1,
        account_login: "developing-today".to_owned(),
        account_type: "Organization".to_owned(),
        repository_selection: "all".to_owned(),
        permissions: json!({"contents": "read", "issues": "write"}),
    };
    assert!(compare(&app, &matching).is_none());

    let drifted_inst = Installation {
        installation_id: 2,
        account_login: "other-org".to_owned(),
        account_type: "Organization".to_owned(),
        repository_selection: "selected".to_owned(),
        permissions: json!({"contents": "write", "checks": "read"}),
    };
    let drift = compare(&app, &drifted_inst).unwrap();
    assert_eq!(drift.missing, vec![("issues".to_owned(), "write".to_owned())]);
    assert_eq!(drift.extra, vec![("checks".to_owned(), "read".to_owned())]);
    assert_eq!(drift.changed.len(), 1);

    let text = render_text(&[drift.clone()]);
    assert!(text.contains("other-org"));
    let rendered_json = render_json(&[drift]);
    assert!(rendered_json.is_array() || rendered_json.is_object());
}

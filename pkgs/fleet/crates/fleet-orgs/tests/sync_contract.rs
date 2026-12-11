#![allow(clippy::unwrap_used, clippy::expect_used)]

use fleet_orgs::sync::{AppMeta, Installation, SyncReport};
use serde_json::json;

#[test]
fn sync_models_preserve_fields() {
    let app = AppMeta {
        slug: "fleet".to_owned(),
        app_id: 7,
        name: "Fleet".to_owned(),
        owner: "developing-today".to_owned(),
        permissions: json!({}),
        events: json!([]),
    };
    let inst = Installation {
        installation_id: 77,
        account_login: "developing-today".to_owned(),
        account_type: "Organization".to_owned(),
        repository_selection: "all".to_owned(),
        permissions: json!({}),
    };
    let report = SyncReport {
        run_id: 3,
        apps: vec![(app.slug.clone(), 1)],
    };

    assert_eq!(app.app_id, 7);
    assert_eq!(inst.installation_id, 77);
    assert_eq!(report.run_id, 3);
    assert_eq!(report.apps.len(), 1);
}

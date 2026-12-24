#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::vfs_location::{Reason, project};
use serde_json::json;

const CID: &str =
    "content/raw-blake3-256.4444444444444444444444444444444444444444444444444444444444444444";

#[test]
fn unknown_fields_relocate_in_sorted_order_and_dollar_keys_use_relocated_list() {
    let proj = project(&json!({
        "schema_version": 1,
        "fields": {
            "content_id": CID,
            "locator": "laptop/h1/f.txt",
            "namespace": "atlas",
            "tenant_scope": "t1",
            "observed_at": 1,
            "access_class": "scope",
            "signer": "s1",
            "z_custom": 1,
            "a_custom": 2,
            "$meta": "reserved"
        },
        "extras": {
            "a_custom": 2,
            "$relocated": "prior-scalar"
        }
    }));
    assert!(proj.projectable);
    let paths: Vec<&str> = proj.reports.iter().map(|r| r.path.as_str()).collect();
    assert_eq!(paths, vec!["$meta", "a_custom", "z_custom"]);
    assert!(
        proj.reports
            .iter()
            .all(|r| r.reason == Reason::UnknownField)
    );

    let extras = proj.extras.unwrap();
    assert_eq!(extras.get("a_custom"), Some(&json!(2)));
    assert_eq!(extras.get("z_custom"), Some(&json!(1)));
    assert_eq!(
        extras.get("$relocated"),
        Some(&json!([
            "prior-scalar",
            {"path": "$meta", "value": "reserved", "reason": "unknown-field"}
        ]))
    );
}

#[test]
fn non_object_extras_or_fields_blocks_projection_and_relocates_under_dollar_path() {
    let bad_extras = project(&json!({
        "schema_version": 1,
        "fields": {
            "content_id": CID,
            "locator": "laptop/h1/f.txt",
            "namespace": "atlas",
            "tenant_scope": "t1",
            "observed_at": 1,
            "access_class": "scope",
            "signer": "s1"
        },
        "extras": [1, 2, 3]
    }));
    assert!(!bad_extras.projectable);
    assert_eq!(bad_extras.reports[0].path, "$extras");
    assert_eq!(bad_extras.reports[0].reason, Reason::TypeMismatch);

    let bad_fields = project(&json!({
        "schema_version": 1,
        "fields": "not-a-map",
        "extras": {}
    }));
    assert!(!bad_fields.projectable);
    assert_eq!(bad_fields.reports[0].path, "$fields");
    assert_eq!(bad_fields.reports[0].reason, Reason::TypeMismatch);
}

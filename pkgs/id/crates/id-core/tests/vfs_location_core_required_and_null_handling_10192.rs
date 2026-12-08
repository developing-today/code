#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::vfs_location::{CORE_REQUIRED, Reason, project};
use serde_json::{Map, Value, json};

const CID: &str =
    "content/raw-blake3-256.1111111111111111111111111111111111111111111111111111111111111111";

fn valid_fields() -> Map<String, Value> {
    let Value::Object(m) = json!({
        "content_id": CID,
        "locator": "laptop/h1/tmp/a.bin",
        "namespace": "atlas",
        "tenant_scope": "tenant:1",
        "observed_at": 1_700_000_000_000_u64,
        "access_class": "scope",
        "signer": "ingest",
    }) else {
        unreachable!()
    };
    m
}

#[test]
fn each_required_field_missing_or_null_blocks_projection_without_relocating() {
    for key in CORE_REQUIRED {
        let mut omitted = valid_fields();
        omitted.remove(key);
        let p1 = project(&json!({"schema_version": 1, "fields": omitted}));
        assert!(!p1.projectable, "omitted {key}");
        assert_eq!(p1.identity(), None);
        assert_eq!(p1.extras.as_ref().unwrap(), &Map::new());
        assert_eq!(p1.reports.len(), 1);
        assert_eq!(p1.reports[0].path, key);
        assert_eq!(p1.reports[0].reason, Reason::MissingRequired);

        let mut nulled = valid_fields();
        nulled.insert(key.to_owned(), Value::Null);
        let p2 = project(&json!({"schema_version": 1, "fields": nulled}));
        assert!(!p2.projectable, "null {key}");
        assert_eq!(p2.reports[0].path, key);
        assert_eq!(p2.reports[0].reason, Reason::MissingRequired);
    }
}

#[test]
fn invalid_or_missing_schema_version_returns_none_view_and_extras() {
    for rec in [
        json!({"schema_version": 0, "fields": {}}),
        json!({"schema_version": 2, "fields": {}}),
        json!({"schema_version": "1", "fields": {}}),
        json!({"fields": {}}),
    ] {
        let proj = project(&rec);
        assert!(!proj.projectable);
        assert_eq!(proj.view, None);
        assert_eq!(proj.extras, None);
        assert_eq!(proj.reports.len(), 1);
        assert_eq!(proj.reports[0].path, "schema_version");
        assert_eq!(proj.reports[0].reason, Reason::UnsupportedVersion);
    }
}

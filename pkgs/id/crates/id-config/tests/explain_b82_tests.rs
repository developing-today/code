#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_config::explain::{SOURCE_DEFAULT, SOURCE_DOCUMENT, SOURCE_FIXED, explain};

const DOC: &str = r#"{
    "schema_version": 1,
    "config_id": "cfg-b82-explain",
    "revision": 2,
    "mode": "single-node",
    "protocol_versions": ["id/1"],
    "ceilings": {
        "max_hops": 4,
        "max_bytes": 4096,
        "max_time_ms": 2000,
        "max_fan_out": 4
    }
}"#;

#[test]
fn source_constants_match_expected_labels() {
    assert_eq!(SOURCE_DEFAULT, "default");
    assert_eq!(SOURCE_DOCUMENT, "document");
    assert_eq!(SOURCE_FIXED, "fixed");
}

#[test]
fn explain_reports_entries_and_formats_display() {
    let explanation = explain(DOC).unwrap();
    let rendered = explanation.to_string();
    assert!(!rendered.is_empty());
    assert!(explanation.entry("mode").is_some());
    assert!(explanation.entry("nonexistent.path").is_none());
}

#[test]
fn explain_rejects_malformed_json() {
    let err = explain("{not valid json").unwrap_err();
    assert!(!err.to_string().is_empty());
}

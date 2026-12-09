#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_config::{explain, SOURCE_DEFAULT, SOURCE_DOCUMENT, SOURCE_FIXED};

fn minimal_config_json(mode: &str) -> String {
    format!(
        r#"{{
            "schema_version": 1,
            "config_id": "cfg-explain-b91",
            "revision": 1,
            "mode": "{mode}",
            "protocol_versions": ["id/2"],
            "ceilings": {{
                "max_hops": 4,
                "max_bytes": 65536,
                "max_time_ms": 5000,
                "max_fan_out": 8
            }}
        }}"#
    )
}

#[test]
fn explain_reports_fixed_gates_and_document_entries() {
    let raw = minimal_config_json("single-node");
    let exp = explain(&raw).expect("valid config must explain");
    assert!(!exp.digest.is_empty());
    assert_eq!(exp.digest.len(), 64);

    let cfg_id = exp.entry("config_id").expect("config_id entry present");
    assert_eq!(cfg_id.source, SOURCE_DOCUMENT);
    assert!(cfg_id.value.contains("cfg-explain-b91"));

    let gate = exp
        .entry("gates.signature-verification")
        .expect("fixed gate entry present");
    assert_eq!(gate.source, SOURCE_FIXED);
}

#[test]
fn explain_is_deterministic_and_display_contains_digest() {
    let raw = minimal_config_json("hosted-tenant");
    let first = explain(&raw).expect("first explain");
    let second = explain(&raw).expect("second explain");
    assert_eq!(first, second);
    let rendered = first.to_string();
    assert!(rendered.contains(&first.digest));
    assert!(first.entry("fanout.deadline_ms").is_some_and(|e| e.source == SOURCE_DEFAULT));
}

#[test]
fn explain_rejects_unknown_fields_and_bad_schema_version() {
    let unknown = r#"{
        "schema_version": 1,
        "config_id": "cfg-bad",
        "revision": 1,
        "mode": "single-node",
        "protocol_versions": ["id/2"],
        "ceilings": {"max_hops": 2, "max_bytes": 1024, "max_time_ms": 1000, "max_fan_out": 2},
        "unexpected_key": true
    }"#;
    assert!(explain(unknown).is_err());

    let wrong_version = r#"{
        "schema_version": 99,
        "config_id": "cfg-bad",
        "revision": 1,
        "mode": "single-node",
        "protocol_versions": ["id/2"],
        "ceilings": {"max_hops": 2, "max_bytes": 1024, "max_time_ms": 1000, "max_fan_out": 2}
    }"#;
    assert!(explain(wrong_version).is_err());
}

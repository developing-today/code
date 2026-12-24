#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Integration tests for `id_config::explain` (Refs #10192).

use id_config::explain::{SOURCE_DEFAULT, SOURCE_DOCUMENT, SOURCE_FIXED, explain};

fn base_doc_json() -> &'static str {
    r#"{
        "schema_version": 1,
        "config_id": "explain-node",
        "revision": 2,
        "mode": "single-node",
        "protocol_versions": ["id/1"],
        "ceilings": {
            "max_hops": 4,
            "max_bytes": 4096,
            "max_time_ms": 2000,
            "max_fan_out": 4
        },
        "behavior": {
            "tier": "hot"
        }
    }"#
}

#[test]
fn explain_populates_digest_and_tracks_document_vs_mode_sources() {
    let exp = explain(base_doc_json()).expect("valid config explains");
    assert_eq!(exp.digest.len(), 64);
    assert!(exp.digest.chars().all(|c| c.is_ascii_hexdigit()));
    let tier = exp
        .entry("behavior.tier")
        .expect("behavior.tier entry exists");
    assert_eq!(tier.source, SOURCE_DOCUMENT);
    let hops = exp
        .entry("behavior.max_hops")
        .expect("behavior.max_hops entry exists");
    assert_eq!(hops.source, "mode:single-node");
}

#[test]
fn explain_reports_fixed_gates_and_default_fanout() {
    let exp = explain(base_doc_json()).expect("valid config explains");
    let gate = exp
        .entry("gates.signature_verification")
        .expect("fixed gate entry exists");
    assert_eq!(gate.source, SOURCE_FIXED);
    assert_eq!(gate.value, "true");
    let deadline = exp
        .entry("fanout.deadline_ms")
        .expect("fanout.deadline_ms entry exists");
    assert_eq!(deadline.source, SOURCE_DEFAULT);
}

#[test]
fn explain_display_is_deterministic_and_non_empty() {
    let a = explain(base_doc_json()).expect("first explain");
    let b = explain(base_doc_json()).expect("second explain");
    assert_eq!(a.digest, b.digest);
    assert_eq!(a.to_string(), b.to_string());
    assert!(a.to_string().contains(&a.digest));
}

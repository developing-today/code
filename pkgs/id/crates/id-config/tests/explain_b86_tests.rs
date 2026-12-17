#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_config::explain::{SOURCE_DEFAULT, SOURCE_DOCUMENT, SOURCE_FIXED, explain};
use id_config::{CONFIG_SCHEMA_VERSION, ConfigDocument, resolved_digest};

fn sample_doc_json() -> String {
    format!(
        r#"{{
            "schema_version": {CONFIG_SCHEMA_VERSION},
            "config_id": "cfg-explain-b86",
            "revision": 2,
            "mode": "hosted-tenant",
            "protocol_versions": ["id/1.0"],
            "ceilings": {{
                "max_hops": 4,
                "max_bytes": 65536,
                "max_time_ms": 5000,
                "max_fan_out": 4
            }},
            "fanout": {{
                "deadline_ms": 4000
            }}
        }}"#
    )
}

#[test]
fn explain_matches_resolved_digest_and_renders_deterministic_text() {
    let raw = sample_doc_json();
    let exp_a = explain(&raw).expect("explain succeeds");
    let exp_b = explain(&raw).expect("explain is deterministic");
    assert_eq!(exp_a, exp_b);

    let resolved = ConfigDocument::parse(&raw).unwrap().resolve().unwrap();
    let digest = resolved_digest(&resolved).unwrap();
    assert_eq!(exp_a.digest, digest);

    let rendered = exp_a.to_string();
    assert!(rendered.contains(&format!("digest = sha256:{digest}")));
}

#[test]
fn explain_reports_document_default_and_fixed_sources() {
    let exp = explain(&sample_doc_json()).expect("explain succeeds");

    let deadline = exp
        .entry("fanout.deadline_ms")
        .expect("deadline entry present");
    assert_eq!(deadline.source, SOURCE_DOCUMENT);
    assert_eq!(deadline.value, "4000");

    let breadth = exp
        .entry("fanout.peer_breadth")
        .expect("breadth entry present");
    assert_eq!(breadth.source, SOURCE_DEFAULT);

    let has_fixed = exp.entries.iter().any(|e| e.source == SOURCE_FIXED);
    assert!(has_fixed);
}

#[test]
fn explain_rejects_invalid_json_document() {
    let err = explain("{not-valid-json");
    assert!(err.is_err());
}

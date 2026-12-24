#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_config::ConfigDocument;
use id_config::explain::{SOURCE_DEFAULT, SOURCE_DOCUMENT, SOURCE_FIXED, explain};
use id_config::rollout::resolved_digest;

const MINIMAL_DOC: &str = r#"{
    "schema_version": 1,
    "config_id": "cfg-explain-b88",
    "revision": 1,
    "mode": "single-node",
    "protocol_versions": ["id/1"],
    "ceilings": {
        "max_hops": 4,
        "max_bytes": 4096,
        "max_time_ms": 2000,
        "max_fan_out": 8
    }
}"#;

#[test]
fn explain_matches_resolved_digest_and_populates_entries() {
    let explanation = explain(MINIMAL_DOC).unwrap();
    let doc = ConfigDocument::parse(MINIMAL_DOC).unwrap();
    let resolved = doc.resolve().unwrap();
    let expected_digest = resolved_digest(&resolved).unwrap();

    assert_eq!(explanation.digest, expected_digest);
    assert_eq!(explanation.digest.len(), 64);
    assert!(!explanation.entries.is_empty());
    assert!(explanation.entry("mode").is_some());
}

#[test]
fn explain_display_is_deterministic_and_includes_digest_footer() {
    let first = explain(MINIMAL_DOC).unwrap();
    let second = explain(MINIMAL_DOC).unwrap();

    let rendered_first = first.to_string();
    let rendered_second = second.to_string();
    assert_eq!(rendered_first, rendered_second);
    assert!(rendered_first.contains(&format!("digest = sha256:{}", first.digest)));
}

#[test]
fn explain_source_constants_are_distinct_and_non_empty() {
    assert_eq!(SOURCE_DEFAULT, "default");
    assert_eq!(SOURCE_DOCUMENT, "document");
    assert_eq!(SOURCE_FIXED, "fixed");
    assert_ne!(SOURCE_DEFAULT, SOURCE_DOCUMENT);
    assert_ne!(SOURCE_DOCUMENT, SOURCE_FIXED);
}

#[test]
fn explain_rejects_malformed_and_unknown_field_documents() {
    assert!(explain("{not-json").is_err());
    let with_unknown = MINIMAL_DOC.replace("\"revision\": 1", "\"revision\": 1, \"extra_key\": 42");
    assert!(explain(&with_unknown).is_err());
}

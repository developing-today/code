#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_config::{ConfigDocument, ConfigError};

const BASE_DOC: &str = r#"{
  "schema_version": 1,
  "config_id": "cfg-parse",
  "revision": 1,
  "mode": "single-node",
  "protocol_versions": ["id/2"],
  "ceilings": {
    "max_hops": 4,
    "max_bytes": 1024,
    "max_time_ms": 5000,
    "max_fan_out": 4
  }
}"#;

#[test]
fn minimal_document_parses_and_resolves() {
    let doc = ConfigDocument::parse(BASE_DOC).unwrap();
    let resolved = doc.resolve().unwrap();
    assert_eq!(resolved.config_id, "cfg-parse");
    assert_eq!(resolved.revision, 1);
}

#[test]
fn duplicate_keys_rejected_in_nested_sections() {
    let dup_ext = BASE_DOC.replace(
        "\"revision\": 1,",
        "\"revision\": 1, \"extensions\": {\"a.b\": 1, \"a.b\": 2},",
    );
    let err = ConfigDocument::parse(&dup_ext).unwrap_err();
    assert!(matches!(err, ConfigError::Parse(_)));
    assert!(err.to_string().contains("duplicate JSON object key"));

    let dup_peer = BASE_DOC.replace(
        "\"revision\": 1,",
        "\"revision\": 1, \"peers\": [{\"peer_id\": \"p1\", \"policy_version\": 1, \"policy_version\": 2}],",
    );
    let err = ConfigDocument::parse(&dup_peer).unwrap_err();
    assert!(matches!(err, ConfigError::Parse(_)));
    assert!(err.to_string().contains("duplicate JSON object key"));
}

#[test]
fn unknown_fields_rejected_across_sections() {
    let cases = [
        "\"extra_root\": true",
        "\"gates\": {\"unknown_gate\": true}",
        "\"behavior\": {\"unknown_behavior\": 1}",
        "\"fanout\": {\"unknown_fanout\": 1}",
        "\"storage\": {\"unknown_store\": {}}",
        "\"links\": {\"unknown_link\": {}}",
        "\"namespaces\": {\"unknown_ns\": true}",
    ];
    for snippet in cases {
        let input = BASE_DOC.replace("\"revision\": 1,", &format!("\"revision\": 1, {snippet},"));
        let err = ConfigDocument::parse(&input).unwrap_err();
        assert!(matches!(err, ConfigError::Parse(_)), "{snippet}: {err}");
        assert!(
            err.to_string().contains("unknown field"),
            "{snippet}: {err}"
        );
    }
}

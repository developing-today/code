#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_config::explain::{SOURCE_DEFAULT, SOURCE_DOCUMENT, SOURCE_FIXED};
use id_config::{ConfigDocument, ConfigError, explain, resolved_digest};

const MINIMAL: &str = r#"{
  "schema_version": 1,
  "config_id": "cfg-explain",
  "revision": 2,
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
fn explain_minimal_document_reports_sources_digest_and_display() {
    let exp = explain(MINIMAL).unwrap();
    let resolved = ConfigDocument::parse(MINIMAL).unwrap().resolve().unwrap();
    assert_eq!(exp.digest, resolved_digest(&resolved).unwrap());

    assert_eq!(exp.entry("schema_version").unwrap().source, SOURCE_DOCUMENT);
    assert_eq!(exp.entry("config_id").unwrap().value, "\"cfg-explain\"");
    assert_eq!(
        exp.entry("behavior.max_hops").unwrap().source,
        "mode:single-node"
    );
    assert_eq!(
        exp.entry("fanout.deadline_ms").unwrap().source,
        SOURCE_DEFAULT
    );
    assert_eq!(
        exp.entry("storage.local_store.adapter").unwrap().source,
        SOURCE_DEFAULT
    );
    assert_eq!(
        exp.entry("namespaces.registry").unwrap().source,
        SOURCE_DEFAULT
    );

    for fixed in [
        "gates.signature_verification",
        "gates.validation",
        "gates.replay_protection",
        "gates.authorization",
        "gates.tenant_scope",
        "links.control.enabled",
    ] {
        let e = exp.entry(fixed).unwrap();
        assert_eq!(e.value, "true", "{fixed}");
        assert_eq!(e.source, SOURCE_FIXED, "{fixed}");
    }

    let rendered = exp.to_string();
    assert!(rendered.ends_with(&format!("digest = sha256:{}", exp.digest)));
    assert_eq!(rendered, explain(MINIMAL).unwrap().to_string());
}

#[test]
fn explain_rejects_invalid_document() {
    let bad = MINIMAL.replace("\"schema_version\": 1", "\"schema_version\": 99");
    assert!(matches!(
        explain(&bad),
        Err(ConfigError::UnsupportedSchemaVersion { found: 99, .. })
    ));
}

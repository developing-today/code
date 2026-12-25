#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_config::{CONFIG_SCHEMA_VERSION, ConfigDocument, ConfigError, FixedGates};

fn base_doc() -> ConfigDocument {
    ConfigDocument::parse(
        r#"{
            "schema_version": 1,
            "config_id": "cfg-gates",
            "revision": 1,
            "mode": "single-node",
            "protocol_versions": ["id/2"],
            "ceilings": {
                "max_hops": 4,
                "max_bytes": 1024,
                "max_time_ms": 5000,
                "max_fan_out": 4
            }
        }"#,
    )
    .unwrap()
}

#[test]
fn schema_version_config_id_and_protocol_allowlist_invariants() {
    let mut doc = base_doc();
    doc.schema_version = 2;
    assert!(matches!(
        doc.validate(),
        Err(ConfigError::UnsupportedSchemaVersion {
            found: 2,
            supported: CONFIG_SCHEMA_VERSION,
        })
    ));

    let mut doc = base_doc();
    doc.config_id = "   ".to_owned();
    assert!(matches!(doc.validate(), Err(ConfigError::EmptyConfigId)));

    let mut doc = base_doc();
    doc.protocol_versions.clear();
    assert!(matches!(
        doc.validate(),
        Err(ConfigError::EmptyProtocolAllowlist)
    ));

    let mut doc = base_doc();
    doc.protocol_versions = vec!["id/2".to_owned(), "id/2".to_owned()];
    assert!(matches!(
        doc.validate(),
        Err(ConfigError::DuplicateProtocolVersion(ref v)) if v == "id/2"
    ));

    let mut doc = base_doc();
    doc.protocol_versions = vec![" ".to_owned()];
    assert!(matches!(
        doc.validate(),
        Err(ConfigError::DuplicateProtocolVersion(_))
    ));
}

#[test]
fn disabling_any_fixed_gate_is_rejected() {
    let cases: [(&str, FixedGates); 5] = [
        (
            "signature-verification",
            FixedGates {
                signature_verification: false,
                ..FixedGates::default()
            },
        ),
        (
            "validation",
            FixedGates {
                validation: false,
                ..FixedGates::default()
            },
        ),
        (
            "replay-protection",
            FixedGates {
                replay_protection: false,
                ..FixedGates::default()
            },
        ),
        (
            "authorization",
            FixedGates {
                authorization: false,
                ..FixedGates::default()
            },
        ),
        (
            "tenant-scope",
            FixedGates {
                tenant_scope: false,
                ..FixedGates::default()
            },
        ),
    ];
    for (gate_id, gates) in cases {
        let mut doc = base_doc();
        doc.gates = gates;
        assert!(
            matches!(doc.validate(), Err(ConfigError::FixedGateDisabled(g)) if g == gate_id),
            "expected FixedGateDisabled({gate_id})"
        );
    }
}

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_config::{
    CONFIG_SCHEMA_VERSION, CeilingOverride, Ceilings, ConfigDocument, ConfigError,
    DEADLINE_MS_LIMIT, FIXED_GATE_IDS, FieldClass, FixedGates, MAX_HOPS_LIMIT, Mode,
    PEER_BREADTH_LIMIT, PER_PEER_TIMEOUT_MS_LIMIT, SyncScope, Tier, field_class,
};

fn minimal_json(mode: &str, max_hops: u32) -> String {
    format!(
        r#"{{
            "schema_version": {CONFIG_SCHEMA_VERSION},
            "config_id": "cfg-core-b86",
            "revision": 1,
            "mode": "{mode}",
            "protocol_versions": ["id/2.0", "id/1.0"],
            "ceilings": {{
                "max_hops": {max_hops},
                "max_bytes": 1048576,
                "max_time_ms": 5000,
                "max_fan_out": 8
            }}
        }}"#
    )
}

#[test]
fn mode_defaults_and_strings_match_contract() {
    assert_eq!(Mode::SingleNode.as_str(), "single-node");
    assert_eq!(Mode::HostedTenant.as_str(), "hosted-tenant");
    assert_eq!(Mode::FederatedRelay.as_str(), "federated-relay");

    let single = Mode::SingleNode.defaults();
    assert_eq!(single.max_hops, 1);
    assert_eq!(single.sync_scope, SyncScope::Metadata);
    assert_eq!(single.tier, Tier::Cold);

    let hosted = Mode::HostedTenant.defaults();
    assert_eq!(hosted.max_hops, 3);
    assert_eq!(hosted.sync_scope, SyncScope::Full);
    assert_eq!(hosted.tier, Tier::Warm);

    let relay = Mode::FederatedRelay.defaults();
    assert_eq!(relay.max_hops, 5);
    assert_eq!(relay.sync_scope, SyncScope::Full);
    assert_eq!(relay.tier, Tier::Hot);
}

#[test]
fn parse_and_resolve_sorts_protocol_versions_and_keeps_fixed_gates() {
    let raw = minimal_json("single-node", 4);
    let doc = ConfigDocument::parse(&raw).expect("valid minimal config");
    assert!(doc.validate().is_ok());

    let resolved = doc.resolve().expect("resolve succeeds");
    assert_eq!(resolved.schema_version, CONFIG_SCHEMA_VERSION);
    assert_eq!(resolved.config_id, "cfg-core-b86");
    assert_eq!(resolved.protocol_versions, vec!["id/1.0", "id/2.0"]);
    assert_eq!(resolved.gates, FixedGates::default());
    assert_eq!(FIXED_GATE_IDS.len(), 5);
}

#[test]
fn ceilings_narrowing_never_widens_and_rejects_out_of_range_hops() {
    let base = Ceilings {
        max_hops: 6,
        max_bytes: 2048,
        max_time_ms: 4000,
        max_fan_out: 10,
    };
    let narrowed = base.narrowed_by(&CeilingOverride {
        max_hops: Some(3),
        max_bytes: Some(4096),
        max_time_ms: None,
        max_fan_out: Some(4),
    });
    assert_eq!(narrowed.max_hops, 3);
    assert_eq!(narrowed.max_bytes, 2048);
    assert_eq!(narrowed.max_time_ms, 4000);
    assert_eq!(narrowed.max_fan_out, 4);

    let bad = minimal_json("single-node", MAX_HOPS_LIMIT + 1);
    let err = ConfigDocument::parse(&bad).unwrap_err();
    assert!(matches!(err, ConfigError::OutOfRange { .. }));
    assert!(DEADLINE_MS_LIMIT >= PER_PEER_TIMEOUT_MS_LIMIT);
    assert!(PEER_BREADTH_LIMIT > 0);
    assert!(matches!(field_class("ceilings.max_hops"), Some(FieldClass::Mechanism)));
}

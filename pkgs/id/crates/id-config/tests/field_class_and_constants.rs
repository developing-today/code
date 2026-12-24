#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_config::{
    CONFIG_SCHEMA_VERSION, DEADLINE_MS_LIMIT, FIXED_GATE_IDS, FieldClass, MAX_HOPS_LIMIT, Mode,
    PEER_BREADTH_LIMIT, PER_PEER_TIMEOUT_MS_LIMIT, ResolvedBehavior, SyncScope, Tier, field_class,
};

#[test]
fn schema_constants_and_fixed_gate_ids_match_contract() {
    assert_eq!(CONFIG_SCHEMA_VERSION, 1);
    assert_eq!(MAX_HOPS_LIMIT, 8);
    assert_eq!(DEADLINE_MS_LIMIT, 60_000);
    assert_eq!(PER_PEER_TIMEOUT_MS_LIMIT, 30_000);
    assert_eq!(PEER_BREADTH_LIMIT, 16);
    assert_eq!(
        FIXED_GATE_IDS,
        [
            "signature-verification",
            "validation",
            "replay-protection",
            "authorization",
            "tenant-scope",
        ]
    );
}

#[test]
fn field_class_classifies_mechanism_behavior_and_unknown_paths() {
    for path in [
        "schema_version",
        "config_id",
        "revision",
        "protocol_versions",
        "ceilings",
        "ceilings.max_hops",
        "gates",
        "gates.replay_protection",
    ] {
        assert_eq!(field_class(path), Some(FieldClass::Mechanism), "{path}");
    }
    for path in [
        "mode",
        "behavior",
        "behavior.tier",
        "overrides",
        "extensions",
        "extensions.example.com/flag",
        "fanout",
        "fanout.deadline_ms",
        "peers",
        "peers.class",
        "storage",
        "tiers",
        "links",
        "namespaces",
    ] {
        assert_eq!(field_class(path), Some(FieldClass::Behavior), "{path}");
    }
    for unknown in ["", "unknown", "policy.foo", "CEILINGS"] {
        assert_eq!(field_class(unknown), None, "{unknown}");
    }
}

#[test]
fn field_class_and_mode_defaults_roundtrip() {
    assert_eq!(
        serde_json::to_string(&FieldClass::Mechanism).unwrap(),
        "\"mechanism\""
    );
    assert_eq!(
        serde_json::to_string(&FieldClass::Behavior).unwrap(),
        "\"behavior\""
    );
    assert_eq!(
        serde_json::from_str::<FieldClass>("\"mechanism\"").unwrap(),
        FieldClass::Mechanism
    );

    assert_eq!(Mode::SingleNode.as_str(), "single-node");
    assert_eq!(Mode::HostedTenant.as_str(), "hosted-tenant");
    assert_eq!(Mode::FederatedRelay.as_str(), "federated-relay");

    assert_eq!(
        Mode::SingleNode.defaults(),
        ResolvedBehavior {
            max_hops: 1,
            sync_scope: SyncScope::Metadata,
            tier: Tier::Cold,
        }
    );
    assert_eq!(
        Mode::HostedTenant.defaults(),
        ResolvedBehavior {
            max_hops: 3,
            sync_scope: SyncScope::Full,
            tier: Tier::Warm,
        }
    );
    assert_eq!(
        Mode::FederatedRelay.defaults(),
        ResolvedBehavior {
            max_hops: 5,
            sync_scope: SyncScope::Full,
            tier: Tier::Hot,
        }
    );
}

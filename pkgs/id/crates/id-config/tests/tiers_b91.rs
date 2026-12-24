#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_config::{
    ConfigDocument, DEFAULT_TIER, Placement, RETENTION_INDEFINITE, ResolvedTiers, TierLookup,
};

#[test]
fn default_tiers_map_default_and_hold_unknown_tiers_in_default() {
    let tiers = ResolvedTiers::default();
    assert!(tiers.is_default());
    assert_eq!(tiers.default_tier().placement, Placement::Local);
    assert_eq!(tiers.default_tier().retention, RETENTION_INDEFINITE);
    assert_eq!(tiers.default_tier().retention_days(), None);

    let mapped = tiers.lookup(DEFAULT_TIER);
    assert!(mapped.allows_placement_dependent_operation());
    assert!(matches!(mapped, TierLookup::Mapped(_)));

    let unknown = tiers.lookup("unconfigured-tier");
    assert!(!unknown.allows_placement_dependent_operation());
    assert!(matches!(unknown, TierLookup::HeldInDefault(_)));
}

#[test]
fn configured_tier_parses_retention_days_and_placement_names() {
    assert_eq!(Placement::Local.as_str(), "local");
    assert_eq!(Placement::ObjectStore.as_str(), "object_store");

    let raw = r#"{
        "schema_version": 1,
        "config_id": "cfg-tiers-b91",
        "revision": 1,
        "mode": "hosted-tenant",
        "protocol_versions": ["id/2"],
        "ceilings": {"max_hops": 4, "max_bytes": 65536, "max_time_ms": 5000, "max_fan_out": 4},
        "tiers": {
            "ephemeral": {"placement": "local", "retention": "30d"}
        }
    }"#;
    let doc: ConfigDocument = serde_json::from_str(raw).expect("valid JSON");
    let resolved = doc.resolve().expect("valid tiers resolve");
    let lookup = resolved.tiers.lookup("ephemeral");
    assert!(lookup.allows_placement_dependent_operation());
    assert_eq!(lookup.policy().retention_days(), Some(30));
}

#[test]
fn invalid_tier_retention_or_unbound_object_store_is_rejected() {
    let bad_retention = r#"{
        "schema_version": 1,
        "config_id": "cfg-tiers-bad",
        "revision": 1,
        "mode": "single-node",
        "protocol_versions": ["id/2"],
        "ceilings": {"max_hops": 2, "max_bytes": 4096, "max_time_ms": 2000, "max_fan_out": 4},
        "tiers": {
            "bad": {"placement": "local", "retention": "0d"}
        }
    }"#;
    let doc1: ConfigDocument = serde_json::from_str(bad_retention).expect("valid JSON");
    assert!(doc1.resolve().is_err());

    let needs_obj = r#"{
        "schema_version": 1,
        "config_id": "cfg-tiers-obj",
        "revision": 1,
        "mode": "single-node",
        "protocol_versions": ["id/2"],
        "ceilings": {"max_hops": 2, "max_bytes": 4096, "max_time_ms": 2000, "max_fan_out": 4},
        "tiers": {
            "archive": {"placement": "object_store", "retention": "90d"}
        }
    }"#;
    let doc2: ConfigDocument = serde_json::from_str(needs_obj).expect("valid JSON");
    assert!(doc2.resolve().is_err());
}

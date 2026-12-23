#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Integration tests for `id_config::tiers` (Refs #10192).

use id_config::tiers::{
    DEFAULT_TIER, Placement, RETENTION_INDEFINITE, ResolvedTiers, TierLookup,
};
use id_config::{ConfigDocument, ConfigError};

#[test]
fn default_tiers_hold_unknown_tiers_in_default_and_forbid_placement_ops() {
    let tiers = ResolvedTiers::default();
    assert!(tiers.is_default());
    assert_eq!(tiers.default_tier().placement, Placement::Local);
    assert_eq!(tiers.default_tier().retention, RETENTION_INDEFINITE);
    assert_eq!(tiers.default_tier().retention_days(), None);

    assert!(matches!(tiers.lookup(DEFAULT_TIER), TierLookup::Mapped(_)));
    let unknown = tiers.lookup("unconfigured-tier");
    assert!(matches!(unknown, TierLookup::HeldInDefault(_)));
    assert!(!unknown.allows_placement_dependent_operation());
    assert_eq!(Placement::Local.as_str(), "local");
    assert_eq!(Placement::ObjectStore.as_str(), "object_store");
}

#[test]
fn custom_local_tier_parses_retention_days_and_resolves() {
    let raw = r#"{
        "schema_version": 1,
        "config_id": "tiers-custom",
        "revision": 1,
        "mode": "single-node",
        "protocol_versions": ["id/1"],
        "ceilings": {"max_hops": 2, "max_bytes": 1024, "max_time_ms": 1000, "max_fan_out": 2},
        "tiers": {
            "ephemeral_30": {"placement": "local", "retention": "30d"}
        }
    }"#;
    let resolved = ConfigDocument::parse(raw)
        .expect("parses")
        .resolve()
        .expect("resolves");
    assert!(!resolved.tiers.is_default());
    let lookup = resolved.tiers.lookup("ephemeral_30");
    assert!(lookup.allows_placement_dependent_operation());
    assert_eq!(lookup.policy().retention_days(), Some(30));
}

#[test]
fn document_rejects_invalid_tier_id_retention_and_unbound_object_store() {
    let bad_ret = r#"{
        "schema_version": 1,
        "config_id": "bad-ret",
        "revision": 1,
        "mode": "single-node",
        "protocol_versions": ["id/1"],
        "ceilings": {"max_hops": 2, "max_bytes": 1024, "max_time_ms": 1000, "max_fan_out": 2},
        "tiers": {"warm": {"retention": "0d"}}
    }"#;
    let err = ConfigDocument::parse(bad_ret)
        .expect("parses")
        .validate()
        .unwrap_err();
    assert!(matches!(err, ConfigError::InvalidTierRetention { .. }));

    let needs_obj = r#"{
        "schema_version": 1,
        "config_id": "needs-obj",
        "revision": 1,
        "mode": "single-node",
        "protocol_versions": ["id/1"],
        "ceilings": {"max_hops": 2, "max_bytes": 1024, "max_time_ms": 1000, "max_fan_out": 2},
        "tiers": {"cold_archive": {"placement": "object_store", "retention": "90d"}}
    }"#;
    let err2 = ConfigDocument::parse(needs_obj)
        .expect("parses")
        .validate()
        .unwrap_err();
    assert!(matches!(err2, ConfigError::TierNeedsObjectStore(ref t) if t == "cold_archive"));
}

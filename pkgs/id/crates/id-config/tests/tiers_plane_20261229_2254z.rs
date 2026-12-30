//! Contract tests for `id_config::tiers` covering `Placement`, `TierPolicy`,
//! `ResolvedTier`, `ResolvedTiers`, `TierLookup` fail-safe `HeldInDefault`
//! gating, and `serde(deny_unknown_fields)` enforcement.
//!
//! Refs #9111.

use std::collections::BTreeMap;

use id_config::tiers::{
    DEFAULT_TIER, MAX_TIER_ID_LEN, Placement, RETENTION_INDEFINITE, ResolvedTier, ResolvedTiers,
    TierLookup, TierPolicy,
};

#[test]
fn placement_wire_names_and_default_tiers_invariants_hold() {
    assert_eq!(DEFAULT_TIER, "default");
    assert_eq!(RETENTION_INDEFINITE, "indefinite");
    assert_eq!(MAX_TIER_ID_LEN, 64);

    assert_eq!(Placement::Local.as_str(), "local");
    assert!(!Placement::Local.is_object_store());
    assert_eq!(Placement::ObjectStore.as_str(), "object_store");
    assert!(Placement::ObjectStore.is_object_store());

    let defaults = ResolvedTiers::default();
    assert!(defaults.is_default());
    assert!(!defaults.is_empty());
    assert_eq!(defaults.len(), 1);
    assert!(defaults.contains_tier(DEFAULT_TIER));
    assert_eq!(defaults.object_store_tier_count(), 0);

    let def_tier = defaults.default_tier();
    assert_eq!(def_tier.placement, Placement::Local);
    assert!(def_tier.is_indefinite());
    assert_eq!(def_tier.retention_days(), None);
}

#[test]
fn lookup_distinguishes_mapped_tiers_from_held_in_default_unknown_tiers() {
    let mut map = BTreeMap::new();
    map.insert(
        String::from(DEFAULT_TIER),
        ResolvedTier {
            placement: Placement::Local,
            retention: String::from(RETENTION_INDEFINITE),
        },
    );
    map.insert(
        String::from("cold_archive"),
        ResolvedTier {
            placement: Placement::ObjectStore,
            retention: String::from("90d"),
        },
    );
    let tiers = ResolvedTiers(map);

    assert!(!tiers.is_default());
    assert_eq!(tiers.len(), 2);
    assert_eq!(tiers.object_store_tier_count(), 1);

    let mapped = tiers.lookup("cold_archive");
    assert!(mapped.is_mapped());
    assert!(!mapped.is_held_in_default());
    assert!(mapped.allows_placement_dependent_operation());
    assert_eq!(mapped.policy().placement, Placement::ObjectStore);
    assert_eq!(mapped.policy().retention_days(), Some(90));
    assert!(!mapped.policy().is_indefinite());

    // Unknown tier is held safely in default and refused for placement-dependent ops.
    let unknown = tiers.lookup("unconfigured-tier");
    assert!(matches!(unknown, TierLookup::HeldInDefault(_)));
    assert!(!unknown.is_mapped());
    assert!(unknown.is_held_in_default());
    assert!(!unknown.allows_placement_dependent_operation());
    assert_eq!(unknown.policy(), tiers.default_tier());
}

#[test]
fn tier_policy_and_resolved_tier_reject_unknown_fields_and_invalid_retention() {
    let parsed_policy: Result<TierPolicy, _> =
        serde_json::from_str(r#"{"placement":"object_store","retention":"30d"}"#);
    assert_eq!(
        parsed_policy.ok(),
        Some(TierPolicy {
            placement: Some(Placement::ObjectStore),
            retention: Some(String::from("30d")),
        })
    );

    let bad_policy: Result<TierPolicy, _> =
        serde_json::from_str(r#"{"placement":"local","unknown_field":true}"#);
    assert!(bad_policy.is_err());

    let bad_resolved: Result<ResolvedTier, _> =
        serde_json::from_str(r#"{"placement":"local","retention":"indefinite","extra":1}"#);
    assert!(bad_resolved.is_err());

    // Non-positive or malformed retention strings yield None from retention_days().
    for raw in ["0d", "d", "-5d", "30h", "indefinite"] {
        let tier = ResolvedTier {
            placement: Placement::Local,
            retention: raw.to_owned(),
        };
        assert_eq!(tier.retention_days(), None);
    }
}

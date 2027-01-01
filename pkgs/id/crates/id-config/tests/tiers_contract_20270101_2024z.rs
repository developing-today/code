//! Contract tests for `id_config::tiers` public constants, defaults, and lookup semantics.
//!
//! Refs #9111.

use id_config::{
    DEFAULT_TIER, MAX_TIER_ID_LEN, Placement, RETENTION_INDEFINITE, ResolvedTier, ResolvedTiers,
    TierPolicy,
};

#[test]
fn tier_constants_and_default_map_are_stable() {
    assert_eq!(DEFAULT_TIER, "default");
    assert_eq!(RETENTION_INDEFINITE, "indefinite");
    assert_eq!(MAX_TIER_ID_LEN, 64);

    let tiers = ResolvedTiers::default();
    assert!(tiers.is_default());
    assert!(!tiers.is_empty());
    assert_eq!(tiers.len(), 1);
    assert!(tiers.contains_tier(DEFAULT_TIER));
    assert!(!tiers.contains_tier("archive"));
    assert_eq!(tiers.object_store_tier_count(), 0);

    let def = tiers.default_tier();
    assert_eq!(def.placement, Placement::Local);
    assert_eq!(def.retention, RETENTION_INDEFINITE);
    assert!(def.is_indefinite());
    assert_eq!(def.retention_days(), None);
}

#[test]
fn placement_wire_names_and_predicates() {
    assert_eq!(Placement::Local.as_str(), "local");
    assert!(!Placement::Local.is_object_store());
    assert_eq!(Placement::ObjectStore.as_str(), "object_store");
    assert!(Placement::ObjectStore.is_object_store());
}

#[test]
fn lookup_holds_unknown_tiers_in_default_and_refuses_placement_ops() {
    let mut tiers = ResolvedTiers::default();
    tiers.0.insert(
        "cold".to_owned(),
        ResolvedTier {
            placement: Placement::ObjectStore,
            retention: "90d".to_owned(),
        },
    );
    assert!(!tiers.is_default());
    assert_eq!(tiers.len(), 2);
    assert_eq!(tiers.object_store_tier_count(), 1);

    let known = tiers.lookup("cold");
    assert!(known.is_mapped());
    assert!(!known.is_held_in_default());
    assert!(known.allows_placement_dependent_operation());
    assert_eq!(known.policy().retention_days(), Some(90));
    assert!(!known.policy().is_indefinite());

    let unknown = tiers.lookup("legacy-unmapped");
    assert!(!unknown.is_mapped());
    assert!(unknown.is_held_in_default());
    assert!(!unknown.allows_placement_dependent_operation());
    assert_eq!(unknown.policy(), tiers.default_tier());
}

#[test]
fn tier_policy_denies_unknown_fields() {
    let bad: Result<TierPolicy, _> = serde_json::from_str("{\"encryption\": \"kms\"}");
    assert!(bad.is_err());

    let ok: Result<TierPolicy, _> =
        serde_json::from_str("{\"placement\": \"local\", \"retention\": \"30d\"}");
    assert!(ok.is_ok());
}

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_config::tiers::{
    DEFAULT_TIER, MAX_TIER_ID_LEN, Placement, RETENTION_INDEFINITE, ResolvedTier, ResolvedTiers,
    TierLookup, TierPolicy,
};

#[test]
fn default_tiers_contains_default_local_indefinite() {
    let tiers = ResolvedTiers::default();
    assert!(tiers.is_default());
    let def = tiers.default_tier();
    assert_eq!(def.placement, Placement::Local);
    assert_eq!(def.retention, RETENTION_INDEFINITE);
    assert_eq!(def.retention_days(), None);
    assert_eq!(DEFAULT_TIER, "default");
    assert_eq!(MAX_TIER_ID_LEN, 64);
}

#[test]
fn lookup_distinguishes_mapped_and_held_in_default() {
    let mut tiers = ResolvedTiers::default();
    tiers.0.insert(
        "archive".to_owned(),
        ResolvedTier {
            placement: Placement::ObjectStore,
            retention: "90d".to_owned(),
        },
    );

    let mapped = tiers.lookup("archive");
    assert!(matches!(mapped, TierLookup::Mapped(_)));
    assert!(mapped.allows_placement_dependent_operation());
    assert_eq!(mapped.policy().placement, Placement::ObjectStore);
    assert_eq!(mapped.policy().retention_days(), Some(90));

    let unmapped = tiers.lookup("unknown-tier");
    assert!(matches!(unmapped, TierLookup::HeldInDefault(_)));
    assert!(!unmapped.allows_placement_dependent_operation());
    assert_eq!(unmapped.policy(), tiers.default_tier());
}

#[test]
fn placement_as_str_and_serde_round_trip() {
    assert_eq!(Placement::Local.as_str(), "local");
    assert_eq!(Placement::ObjectStore.as_str(), "object_store");
    let encoded = serde_json::to_string(&Placement::ObjectStore).unwrap();
    assert_eq!(encoded, "\"object_store\"");
    let decoded: Placement = serde_json::from_str(&encoded).unwrap();
    assert_eq!(decoded, Placement::ObjectStore);
}

#[test]
fn tier_policy_rejects_unknown_fields() {
    let raw = r#"{"placement":"local","retention":"30d","unknown":true}"#;
    let parsed: Result<TierPolicy, _> = serde_json::from_str(raw);
    assert!(parsed.is_err());
}

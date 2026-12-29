#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_config::tiers::{
    DEFAULT_TIER, MAX_TIER_ID_LEN, Placement, RETENTION_INDEFINITE, ResolvedTier, ResolvedTiers,
    TierLookup, TierPolicy,
};

#[test]
fn tier_constants_and_placement_strings() {
    assert_eq!(DEFAULT_TIER, "default");
    assert_eq!(RETENTION_INDEFINITE, "indefinite");
    assert_eq!(MAX_TIER_ID_LEN, 64);
    assert_eq!(Placement::Local.as_str(), "local");
    assert_eq!(Placement::ObjectStore.as_str(), "object_store");
}

#[test]
fn default_resolved_tiers_lookup_maps_default_and_holds_unknown() {
    let tiers = ResolvedTiers::default();
    assert!(tiers.is_default());
    assert_eq!(tiers.default_tier().placement, Placement::Local);
    assert_eq!(tiers.default_tier().retention_days(), None);

    let mapped = tiers.lookup(DEFAULT_TIER);
    assert!(matches!(mapped, TierLookup::Mapped(_)));
    assert!(mapped.allows_placement_dependent_operation());

    let held = tiers.lookup("unconfigured-tier");
    assert!(matches!(held, TierLookup::HeldInDefault(_)));
    assert!(!held.allows_placement_dependent_operation());
    assert_eq!(held.policy(), tiers.default_tier());
}

#[test]
fn resolved_tier_parses_day_retention_and_serde_policy() {
    let tier = ResolvedTier {
        placement: Placement::ObjectStore,
        retention: "30d".to_owned(),
    };
    assert_eq!(tier.retention_days(), Some(30));

    let mut map = BTreeMap::new();
    map.insert(
        DEFAULT_TIER.to_owned(),
        ResolvedTiers::default().default_tier().clone(),
    );
    map.insert("archive".to_owned(), tier);
    let tiers = ResolvedTiers(map);
    assert!(!tiers.is_default());
    assert_eq!(tiers.lookup("archive").policy().retention_days(), Some(30));

    let policy: TierPolicy =
        serde_json::from_str(r#"{"placement":"local","retention":"7d"}"#).unwrap();
    assert_eq!(policy.placement, Some(Placement::Local));
    assert_eq!(policy.retention.as_deref(), Some("7d"));
}

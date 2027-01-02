//! Additive cloud/storage tier placement and retention contract tests for
//! `id-config::tiers` (`Refs #10178`, `Refs #9111`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_config::tiers::{
    DEFAULT_TIER, MAX_TIER_ID_LEN, Placement, RETENTION_INDEFINITE, ResolvedTier, ResolvedTiers,
    TierLookup, TierPolicy,
};

#[test]
fn default_resolved_tiers_exposes_local_indefinite_default_policy() {
    assert_eq!(DEFAULT_TIER, "default");
    assert_eq!(RETENTION_INDEFINITE, "indefinite");
    assert_eq!(MAX_TIER_ID_LEN, 64);

    let tiers = ResolvedTiers::default();
    assert!(tiers.is_default());
    assert!(!tiers.is_empty());
    assert_eq!(tiers.len(), 1);
    assert!(tiers.contains_tier(DEFAULT_TIER));
    assert_eq!(tiers.object_store_tier_count(), 0);

    let def = tiers.default_tier();
    assert_eq!(def.placement, Placement::Local);
    assert_eq!(def.placement.as_str(), "local");
    assert!(!def.placement.is_object_store());
    assert!(def.is_indefinite());
    assert_eq!(def.retention_days(), None);
}

#[test]
fn lookup_holds_unknown_tiers_in_default_and_blocks_placement_ops() {
    let mut map = BTreeMap::new();
    map.insert(
        DEFAULT_TIER.to_owned(),
        ResolvedTier {
            placement: Placement::Local,
            retention: RETENTION_INDEFINITE.to_owned(),
        },
    );
    map.insert(
        "cold-archive".to_owned(),
        ResolvedTier {
            placement: Placement::ObjectStore,
            retention: "180d".to_owned(),
        },
    );
    let tiers = ResolvedTiers(map);

    assert!(!tiers.is_default());
    assert_eq!(tiers.len(), 2);
    assert_eq!(tiers.object_store_tier_count(), 1);

    let mapped = tiers.lookup("cold-archive");
    assert!(matches!(mapped, TierLookup::Mapped(_)));
    assert!(mapped.is_mapped());
    assert!(!mapped.is_held_in_default());
    assert!(mapped.allows_placement_dependent_operation());
    assert_eq!(mapped.policy().placement, Placement::ObjectStore);
    assert_eq!(mapped.policy().placement.as_str(), "object_store");
    assert!(mapped.policy().placement.is_object_store());
    assert_eq!(mapped.policy().retention_days(), Some(180));
    assert!(!mapped.policy().is_indefinite());

    let unknown = tiers.lookup("unmapped-legacy");
    assert!(matches!(unknown, TierLookup::HeldInDefault(_)));
    assert!(!unknown.is_mapped());
    assert!(unknown.is_held_in_default());
    assert!(!unknown.allows_placement_dependent_operation());
    assert_eq!(unknown.policy(), tiers.default_tier());
}

#[test]
fn retention_parsing_and_tier_policy_fail_closed_deserialization() {
    let thirty_days = ResolvedTier {
        placement: Placement::Local,
        retention: "30d".to_owned(),
    };
    assert_eq!(thirty_days.retention_days(), Some(30));
    assert!(!thirty_days.is_indefinite());

    for invalid in ["0d", "-5d", "30h", "forever", ""] {
        let malformed = ResolvedTier {
            placement: Placement::Local,
            retention: invalid.to_owned(),
        };
        assert_eq!(malformed.retention_days(), None);
        assert!(!malformed.is_indefinite());
    }

    let valid: TierPolicy =
        serde_json::from_str(r#"{"placement":"object_store","retention":"90d"}"#)
            .expect("valid tier policy must deserialize");
    assert_eq!(valid.placement, Some(Placement::ObjectStore));
    assert_eq!(valid.retention.as_deref(), Some("90d"));

    // deny_unknown_fields must reject unrecognized keys fail-closed.
    let unknown_field = serde_json::from_str::<TierPolicy>(
        r#"{"placement":"local","retention":"30d","extra_flag":true}"#,
    );
    assert!(unknown_field.is_err());
}

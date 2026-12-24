#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_config::{
    ConfigDocument, DEFAULT_TIER, MAX_TIER_ID_LEN, Placement, RETENTION_INDEFINITE, ResolvedTiers,
    TierLookup, TierPolicy,
};

#[test]
fn tier_constants_default_map_and_lookup_semantics() {
    assert_eq!(DEFAULT_TIER, "default");
    assert_eq!(RETENTION_INDEFINITE, "indefinite");
    assert_eq!(MAX_TIER_ID_LEN, 64);
    assert_eq!(Placement::Local.as_str(), "local");
    assert_eq!(Placement::ObjectStore.as_str(), "object_store");

    let defaults = ResolvedTiers::default();
    assert!(defaults.is_default());
    assert_eq!(defaults.default_tier().placement, Placement::Local);
    assert_eq!(defaults.default_tier().retention, "indefinite");
    assert_eq!(defaults.default_tier().retention_days(), None);

    let mapped = defaults.lookup("default");
    assert!(matches!(mapped, TierLookup::Mapped(_)));
    assert!(mapped.allows_placement_dependent_operation());

    let unmapped = defaults.lookup("archive");
    assert!(matches!(unmapped, TierLookup::HeldInDefault(_)));
    assert!(!unmapped.allows_placement_dependent_operation());
    assert_eq!(unmapped.policy(), defaults.default_tier());
}

#[test]
fn custom_tier_maps_and_parses_retention_days() {
    let mut doc = ConfigDocument::parse(
        r#"{
            "schema_version": 1,
            "config_id": "cfg-tiers",
            "revision": 1,
            "mode": "single-node",
            "protocol_versions": ["id/2"],
            "ceilings": {"max_hops": 2, "max_bytes": 512, "max_time_ms": 1000, "max_fan_out": 2}
        }"#,
    )
    .unwrap();
    doc.tiers.insert(
        "ephemeral_30".to_owned(),
        TierPolicy {
            placement: Some(Placement::Local),
            retention: Some("30d".to_owned()),
        },
    );

    let resolved = doc.resolve().unwrap();
    assert!(!resolved.tiers.is_default());
    let lookup = resolved.tiers.lookup("ephemeral_30");
    assert!(lookup.allows_placement_dependent_operation());
    assert_eq!(lookup.policy().retention_days(), Some(30));
    assert!(
        resolved
            .tiers
            .lookup("default")
            .allows_placement_dependent_operation()
    );
}

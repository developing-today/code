#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_config::{
    CONFIG_SCHEMA_VERSION, ConfigDocument, DEFAULT_TIER, Placement, RETENTION_INDEFINITE,
    ResolvedTiers, TierLookup,
};

fn doc_with_tiers(tiers_block: &str) -> String {
    format!(
        r#"{{
  "schema_version": {CONFIG_SCHEMA_VERSION},
  "config_id": "cfg-tiers",
  "revision": 1,
  "mode": "single-node",
  "protocol_versions": ["id/1.0"],
  "ceilings": {{
    "max_hops": 4,
    "max_bytes": 1048576,
    "max_time_ms": 5000,
    "max_fan_out": 4
  }}{tiers_block}
}}"#
    )
}

#[test]
fn omitted_tiers_resolves_to_builtin_local_indefinite_default() {
    let doc = ConfigDocument::parse(&doc_with_tiers("")).unwrap();
    let resolved = doc.resolve().unwrap();

    assert!(resolved.tiers.is_default());
    assert_eq!(resolved.tiers.len(), 1);
    assert!(!resolved.tiers.is_empty());
    assert!(resolved.tiers.contains_tier(DEFAULT_TIER));
    assert_eq!(resolved.tiers.object_store_tier_count(), 0);

    let default_tier = resolved.tiers.default_tier();
    assert_eq!(default_tier.placement, Placement::Local);
    assert_eq!(default_tier.placement.as_str(), "local");
    assert!(!default_tier.placement.is_object_store());
    assert!(default_tier.is_indefinite());
    assert_eq!(default_tier.retention, RETENTION_INDEFINITE);
    assert_eq!(default_tier.retention_days(), None);
}

#[test]
fn named_tiers_map_retention_days_and_unknown_tiers_are_held_in_default() {
    let tiers_json = r#",
  "tiers": {
    "ephemeral": { "placement": "local", "retention": "7d" },
    "archive-local": { "retention": "365d" }
  }"#;
    let doc = ConfigDocument::parse(&doc_with_tiers(tiers_json)).unwrap();
    let resolved = doc.resolve().unwrap();

    assert!(!resolved.tiers.is_default());
    assert_eq!(resolved.tiers.len(), 3);
    assert!(resolved.tiers.contains_tier("ephemeral"));
    assert!(resolved.tiers.contains_tier("archive-local"));

    let eph = resolved.tiers.lookup("ephemeral");
    assert!(eph.is_mapped());
    assert!(!eph.is_held_in_default());
    assert!(eph.allows_placement_dependent_operation());
    assert_eq!(eph.policy().retention_days(), Some(7));
    assert!(!eph.policy().is_indefinite());

    let arch = resolved.tiers.lookup("archive-local");
    assert!(arch.is_mapped());
    assert_eq!(arch.policy().placement, Placement::Local);
    assert_eq!(arch.policy().retention_days(), Some(365));

    // Unknown tier identifiers are held in default and refuse placement-dependent ops.
    let unknown = resolved.tiers.lookup("never-configured-tier");
    assert!(matches!(unknown, TierLookup::HeldInDefault(_)));
    assert!(unknown.is_held_in_default());
    assert!(!unknown.is_mapped());
    assert!(!unknown.allows_placement_dependent_operation());
    assert_eq!(unknown.policy(), resolved.tiers.default_tier());
}

#[test]
fn object_store_tier_without_adapter_and_invalid_retention_fail_closed() {
    let obj_store_tiers = r#",
  "tiers": {
    "cold": { "placement": "object_store", "retention": "90d" }
  }"#;
    let doc = ConfigDocument::parse(&doc_with_tiers(obj_store_tiers)).unwrap();
    assert!(doc.resolve().is_err());

    let zero_days = r#",
  "tiers": {
    "bad": { "placement": "local", "retention": "0d" }
  }"#;
    let bad_doc = ConfigDocument::parse(&doc_with_tiers(zero_days)).unwrap();
    assert!(bad_doc.resolve().is_err());

    assert_eq!(ResolvedTiers::default().len(), 1);
}

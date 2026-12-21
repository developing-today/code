#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_config::tiers::{
    DEFAULT_TIER, Placement, RETENTION_INDEFINITE, ResolvedTiers, TierLookup,
};
use id_config::{CONFIG_SCHEMA_VERSION, ConfigDocument, ConfigError};

#[test]
fn default_tiers_hold_unknown_tier_in_default_and_refuse_placement_ops() {
    let tiers = ResolvedTiers::default();
    assert!(tiers.is_default());
    assert_eq!(tiers.default_tier().placement, Placement::Local);
    assert_eq!(tiers.default_tier().retention, RETENTION_INDEFINITE);
    assert_eq!(tiers.default_tier().retention_days(), None);

    let mapped = tiers.lookup(DEFAULT_TIER);
    assert!(matches!(mapped, TierLookup::Mapped(_)));
    assert!(mapped.allows_placement_dependent_operation());

    let unknown = tiers.lookup("ephemeral-unknown");
    assert!(matches!(unknown, TierLookup::HeldInDefault(_)));
    assert!(!unknown.allows_placement_dependent_operation());
}

#[test]
fn configured_day_retention_parses_days_cleanly() {
    let raw = format!(
        r#"{{
  "schema_version": {CONFIG_SCHEMA_VERSION},
  "config_id": "cfg-tiers",
  "revision": 1,
  "mode": "single-node",
  "protocol_versions": ["id/1.0"],
  "ceilings": {{ "max_hops": 4, "max_bytes": 1024, "max_time_ms": 1000, "max_fan_out": 2 }},
  "tiers": {{
    "scratch": {{ "placement": "local", "retention": "30d" }}
  }}
}}"#
    );
    let resolved = ConfigDocument::parse(&raw).unwrap().resolve().unwrap();
    let lookup = resolved.tiers.lookup("scratch");
    assert!(lookup.allows_placement_dependent_operation());
    assert_eq!(lookup.policy().retention_days(), Some(30));
    assert_eq!(Placement::Local.as_str(), "local");
    assert_eq!(Placement::ObjectStore.as_str(), "object_store");
}

#[test]
fn object_store_tier_without_bound_object_store_rejects() {
    let raw = format!(
        r#"{{
  "schema_version": {CONFIG_SCHEMA_VERSION},
  "config_id": "cfg-tier-obj",
  "revision": 1,
  "mode": "single-node",
  "protocol_versions": ["id/1.0"],
  "ceilings": {{ "max_hops": 4, "max_bytes": 1024, "max_time_ms": 1000, "max_fan_out": 2 }},
  "tiers": {{
    "archive": {{ "placement": "object_store", "retention": "90d" }}
  }}
}}"#
    );
    let doc = ConfigDocument::parse(&raw).unwrap();
    assert!(matches!(
        doc.resolve(),
        Err(ConfigError::TierNeedsObjectStore(_))
    ));
}

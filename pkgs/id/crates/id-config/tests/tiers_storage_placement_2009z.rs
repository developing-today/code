//! Integration tests for `id_config::tiers` placement, retention, and fail-closed validation.
//!
//! Refs #9111, #10194.

use id_config::{
    ConfigDocument, ConfigError, DEFAULT_TIER, MAX_TIER_ID_LEN, Placement, RETENTION_INDEFINITE,
    TierLookup, resolved_digest,
};

#[test]
fn absent_tiers_resolves_to_builtin_default_and_omits_from_canonical_json() {
    let raw = r#"{
        "schema_version": 1,
        "config_id": "tiers-default",
        "revision": 1,
        "mode": "hosted-tenant",
        "protocol_versions": ["id/2"],
        "ceilings": {"max_hops": 3, "max_bytes": 4096, "max_time_ms": 5000, "max_fan_out": 4}
    }"#;

    let doc = ConfigDocument::parse(raw);
    assert!(doc.is_ok());
    let Ok(parsed) = doc else {
        return;
    };
    let res = parsed.resolve();
    assert!(res.is_ok());
    let Ok(resolved) = res else {
        return;
    };

    assert!(resolved.tiers.is_default());
    assert_eq!(resolved.tiers.len(), 1);
    assert!(!resolved.tiers.is_empty());
    assert!(resolved.tiers.contains_tier(DEFAULT_TIER));
    assert_eq!(resolved.tiers.object_store_tier_count(), 0);

    let def = resolved.tiers.default_tier();
    assert_eq!(def.placement, Placement::Local);
    assert_eq!(def.retention, RETENTION_INDEFINITE);
    assert!(def.is_indefinite());
    assert_eq!(def.retention_days(), None);

    let canonical = resolved.canonical_json();
    assert!(canonical.is_ok());
    if let Ok(json) = canonical {
        assert!(!json.contains("\"tiers\""));
    }
    assert!(resolved_digest(&resolved).is_ok());
}

#[test]
fn custom_local_tiers_parse_retention_and_hold_unknown_tiers_safely_in_default() {
    let raw = r#"{
        "schema_version": 1,
        "config_id": "tiers-custom",
        "revision": 2,
        "mode": "hosted-tenant",
        "protocol_versions": ["id/2"],
        "ceilings": {"max_hops": 3, "max_bytes": 4096, "max_time_ms": 5000, "max_fan_out": 4},
        "tiers": {
            "ephemeral_30": {"placement": "local", "retention": "30d"},
            "audit-log": {"retention": "indefinite"}
        }
    }"#;

    let doc = ConfigDocument::parse(raw);
    assert!(doc.is_ok());
    let Ok(parsed) = doc else {
        return;
    };
    let res = parsed.resolve();
    assert!(res.is_ok());
    let Ok(resolved) = res else {
        return;
    };

    assert!(!resolved.tiers.is_default());
    assert_eq!(resolved.tiers.len(), 3);
    assert!(resolved.tiers.contains_tier(DEFAULT_TIER));
    assert!(resolved.tiers.contains_tier("ephemeral_30"));
    assert!(resolved.tiers.contains_tier("audit-log"));

    let eph = resolved.tiers.lookup("ephemeral_30");
    assert!(eph.is_mapped());
    assert!(eph.allows_placement_dependent_operation());
    assert_eq!(eph.policy().placement, Placement::Local);
    assert_eq!(eph.policy().retention_days(), Some(30));
    assert!(!eph.policy().is_indefinite());

    let audit = resolved.tiers.lookup("audit-log");
    assert!(audit.is_mapped());
    assert!(audit.policy().is_indefinite());
    assert_eq!(audit.policy().retention_days(), None);

    // Unknown tier ID is held in default and refuses placement-dependent operations.
    let unknown = resolved.tiers.lookup("unmapped-legacy");
    assert!(matches!(unknown, TierLookup::HeldInDefault(_)));
    assert!(unknown.is_held_in_default());
    assert!(!unknown.is_mapped());
    assert!(!unknown.allows_placement_dependent_operation());
    assert_eq!(unknown.policy(), resolved.tiers.default_tier());
}

#[test]
fn invalid_tier_id_retention_and_unbound_object_store_reject_fail_closed() {
    let too_long_id = "a".repeat(MAX_TIER_ID_LEN + 1);
    let long_tier_json = format!(
        r#"{{
            "schema_version": 1, "config_id": "t", "revision": 1, "mode": "single-node",
            "protocol_versions": ["id/2"],
            "ceilings": {{"max_hops": 2, "max_bytes": 1024, "max_time_ms": 5000, "max_fan_out": 2}},
            "tiers": {{"{too_long_id}": {{"placement": "local"}}}}
        }}"#
    );
    assert!(matches!(
        ConfigDocument::parse(&long_tier_json).and_then(|d| d.resolve()),
        Err(ConfigError::InvalidTierId(ref id)) if id == &too_long_id
    ));

    let bad_chars_json = r#"{
        "schema_version": 1, "config_id": "t", "revision": 1, "mode": "single-node",
        "protocol_versions": ["id/2"],
        "ceilings": {"max_hops": 2, "max_bytes": 1024, "max_time_ms": 5000, "max_fan_out": 2},
        "tiers": {"bad/tier": {"placement": "local"}}
    }"#;
    assert!(matches!(
        ConfigDocument::parse(bad_chars_json).and_then(|d| d.resolve()),
        Err(ConfigError::InvalidTierId(ref id)) if id == "bad/tier"
    ));

    let zero_days_json = r#"{
        "schema_version": 1, "config_id": "t", "revision": 1, "mode": "single-node",
        "protocol_versions": ["id/2"],
        "ceilings": {"max_hops": 2, "max_bytes": 1024, "max_time_ms": 5000, "max_fan_out": 2},
        "tiers": {"zero": {"retention": "0d"}}
    }"#;
    assert!(matches!(
        ConfigDocument::parse(zero_days_json).and_then(|d| d.resolve()),
        Err(ConfigError::InvalidTierRetention { ref tier, ref retention })
            if tier == "zero" && retention == "0d"
    ));

    let unbound_obj_store = r#"{
        "schema_version": 1, "config_id": "t", "revision": 1, "mode": "single-node",
        "protocol_versions": ["id/2"],
        "ceilings": {"max_hops": 2, "max_bytes": 1024, "max_time_ms": 5000, "max_fan_out": 2},
        "tiers": {"cold_archive": {"placement": "object_store", "retention": "365d"}}
    }"#;
    assert!(matches!(
        ConfigDocument::parse(unbound_obj_store).and_then(|d| d.resolve()),
        Err(ConfigError::TierNeedsObjectStore(ref id)) if id == "cold_archive"
    ));
}

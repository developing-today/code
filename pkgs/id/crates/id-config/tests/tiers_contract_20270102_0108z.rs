//! Contract tests for `id_config::tiers` (developing-today/code#10194, #9111).
//!
//! Verifies end-to-end `ConfigDocument` tier resolution, digest-preserving
//! default omission, `TierLookup::HeldInDefault` safety for unmapped tiers,
//! identifier/retention validation, and object-store binding requirements.

use id_config::{
    ConfigDocument, ConfigError, DEFAULT_TIER, MAX_TIER_ID_LEN, Placement, RETENTION_INDEFINITE,
    ResolvedTiers, TierLookup,
};

fn doc_with_tiers(extra_field: &str) -> String {
    format!(
        r#"{{
            "schema_version": 1,
            "config_id": "lane-a-tiers-contract",
            "revision": 1,
            "mode": "single-node",
            "protocol_versions": ["v1"],
            "ceilings": {{
                "max_hops": 2,
                "max_bytes": 4096,
                "max_time_ms": 5000,
                "max_fan_out": 4
            }}{extra_field}
        }}"#
    )
}

#[test]
fn absent_and_explicit_builtin_default_tier_preserve_canonical_digest()
-> Result<(), Box<dyn std::error::Error>> {
    let absent = ConfigDocument::parse(&doc_with_tiers(""))?.resolve()?;
    let empty_map = ConfigDocument::parse(&doc_with_tiers(r#", "tiers": {}"#))?.resolve()?;
    let null_fields = ConfigDocument::parse(&doc_with_tiers(
        r#", "tiers": { "default": { "placement": null, "retention": null } }"#,
    ))?
    .resolve()?;
    let explicit_default = ConfigDocument::parse(&doc_with_tiers(
        r#", "tiers": { "default": { "placement": "local", "retention": "indefinite" } }"#,
    ))?
    .resolve()?;

    for resolved in [&absent, &empty_map, &null_fields, &explicit_default] {
        assert!(resolved.tiers.is_default());
        assert_eq!(resolved.tiers, ResolvedTiers::default());
        assert_eq!(resolved.tiers.len(), 1);
        assert!(!resolved.tiers.is_empty());
        assert!(resolved.tiers.contains_tier(DEFAULT_TIER));
        assert_eq!(resolved.tiers.object_store_tier_count(), 0);
        assert_eq!(resolved.tiers.default_tier().placement, Placement::Local);
        assert_eq!(
            resolved.tiers.default_tier().retention,
            RETENTION_INDEFINITE
        );
        assert!(resolved.tiers.default_tier().is_indefinite());
        assert_eq!(resolved.tiers.default_tier().retention_days(), None);
    }

    let base_json = absent.canonical_json()?;
    assert!(!base_json.contains("\"tiers\""));
    assert_eq!(base_json, empty_map.canonical_json()?);
    assert_eq!(base_json, null_fields.canonical_json()?);
    assert_eq!(base_json, explicit_default.canonical_json()?);
    Ok(())
}

#[test]
fn custom_local_tiers_resolve_with_retention_and_always_include_default()
-> Result<(), Box<dyn std::error::Error>> {
    let resolved = ConfigDocument::parse(&doc_with_tiers(
        r#", "tiers": {
            "hot-30d": { "placement": "local", "retention": "30d" },
            "ephemeral_1d": { "retention": "1d" },
            "pinned": {}
        }"#,
    ))?
    .resolve()?;

    assert!(!resolved.tiers.is_default());
    assert_eq!(resolved.tiers.len(), 4);
    assert!(resolved.tiers.contains_tier(DEFAULT_TIER));
    assert!(resolved.tiers.contains_tier("hot-30d"));
    assert!(resolved.tiers.contains_tier("ephemeral_1d"));
    assert!(resolved.tiers.contains_tier("pinned"));

    let hot = resolved.tiers.lookup("hot-30d");
    assert!(hot.is_mapped());
    assert!(!hot.is_held_in_default());
    assert!(hot.allows_placement_dependent_operation());
    assert_eq!(hot.policy().placement, Placement::Local);
    assert_eq!(hot.policy().placement.as_str(), "local");
    assert!(!hot.policy().placement.is_object_store());
    assert_eq!(hot.policy().retention_days(), Some(30));
    assert!(!hot.policy().is_indefinite());

    let eph = resolved.tiers.lookup("ephemeral_1d");
    assert!(eph.is_mapped());
    assert_eq!(eph.policy().placement, Placement::Local);
    assert_eq!(eph.policy().retention_days(), Some(1));

    let pinned = resolved.tiers.lookup("pinned");
    assert!(pinned.is_mapped());
    assert_eq!(pinned.policy().placement, Placement::Local);
    assert!(pinned.policy().is_indefinite());
    assert_eq!(pinned.policy().retention_days(), None);
    assert!(resolved.canonical_json()?.contains("\"tiers\""));
    Ok(())
}

#[test]
fn unknown_tier_is_held_in_default_and_refuses_placement_ops()
-> Result<(), Box<dyn std::error::Error>> {
    let resolved = ConfigDocument::parse(&doc_with_tiers(
        r#", "tiers": { "default": { "placement": "local", "retention": "90d" } }"#,
    ))?
    .resolve()?;

    let lookup = resolved.tiers.lookup("unmapped-legacy-tier");
    assert!(matches!(lookup, TierLookup::HeldInDefault(_)));
    assert!(!lookup.is_mapped());
    assert!(lookup.is_held_in_default());
    assert!(!lookup.allows_placement_dependent_operation());
    assert_eq!(lookup.policy().placement, Placement::Local);
    assert_eq!(lookup.policy().retention_days(), Some(90));
    assert_eq!(lookup.policy(), resolved.tiers.default_tier());
    Ok(())
}

#[test]
fn tier_id_and_retention_validation_rejects_malformed_inputs()
-> Result<(), Box<dyn std::error::Error>> {
    let max_id = "t".repeat(MAX_TIER_ID_LEN);
    let ok_doc = ConfigDocument::parse(&doc_with_tiers(&format!(
        r#", "tiers": {{ "{max_id}": {{ "retention": "7d" }} }}"#
    )))?;
    ok_doc.validate()?;

    let over_id = "t".repeat(MAX_TIER_ID_LEN + 1);
    for bad_id in ["", "has space", "bad.dot", "bad/slash", over_id.as_str()] {
        let doc = ConfigDocument::parse(&doc_with_tiers(&format!(
            r#", "tiers": {{ "{bad_id}": {{}} }}"#
        )))?;
        let err = doc.validate();
        assert!(
            matches!(err, Err(ConfigError::InvalidTierId(ref s)) if s == bad_id),
            "expected InvalidTierId for {bad_id:?}, got {err:?}"
        );
    }

    for bad_ret in ["", "0d", "d", "30h", "-5d", "30D", "99999999999999d"] {
        let doc = ConfigDocument::parse(&doc_with_tiers(&format!(
            r#", "tiers": {{ "custom": {{ "retention": "{bad_ret}" }} }}"#
        )))?;
        let err = doc.validate();
        assert!(
            matches!(
                err,
                Err(ConfigError::InvalidTierRetention { ref tier, ref retention })
                    if tier == "custom" && retention == bad_ret
            ),
            "expected InvalidTierRetention for {bad_ret:?}, got {err:?}"
        );
    }
    Ok(())
}

#[test]
fn object_store_placement_requires_bound_object_store_and_unknown_fields_fail_closed()
-> Result<(), Box<dyn std::error::Error>> {
    let doc = ConfigDocument::parse(&doc_with_tiers(
        r#", "tiers": { "cold-archive": { "placement": "object_store", "retention": "365d" } }"#,
    ))?;
    let err = doc.validate();
    assert!(
        matches!(err, Err(ConfigError::TierNeedsObjectStore(ref s)) if s == "cold-archive"),
        "expected TierNeedsObjectStore, got {err:?}"
    );

    let unknown_field = ConfigDocument::parse(&doc_with_tiers(
        r#", "tiers": { "hot": { "placement": "local", "authorize_read": true } }"#,
    ));
    assert!(
        matches!(unknown_field, Err(ConfigError::Parse(_))),
        "expected Parse error for unknown tier field, got {unknown_field:?}"
    );
    Ok(())
}

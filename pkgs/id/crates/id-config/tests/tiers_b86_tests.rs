#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_config::{
    CONFIG_SCHEMA_VERSION, ConfigDocument, DEFAULT_TIER, MAX_TIER_ID_LEN, Placement,
    RETENTION_INDEFINITE, TierLookup,
};

fn doc_with_tiers(tiers_json: &str) -> String {
    format!(
        r#"{{
            "schema_version": {CONFIG_SCHEMA_VERSION},
            "config_id": "cfg-tiers-b86",
            "revision": 1,
            "mode": "single-node",
            "protocol_versions": ["id/1.0"],
            "ceilings": {{
                "max_hops": 2,
                "max_bytes": 4096,
                "max_time_ms": 3000,
                "max_fan_out": 4
            }},
            "tiers": {tiers_json}
        }}"#
    )
}

#[test]
fn default_tiers_and_placement_constants_behave_as_expected() {
    assert_eq!(DEFAULT_TIER, "default");
    assert_eq!(RETENTION_INDEFINITE, "indefinite");
    assert_eq!(MAX_TIER_ID_LEN, 64);

    let resolved = ConfigDocument::parse(&doc_with_tiers("{}"))
        .unwrap()
        .resolve()
        .unwrap();
    assert!(resolved.tiers.is_default());
    let def = resolved.tiers.default_tier();
    assert_eq!(def.retention, RETENTION_INDEFINITE);
    assert_eq!(def.retention_days(), None);
    assert!(!def.placement.as_str().is_empty());
}

#[test]
fn custom_tier_lookup_distinguishes_mapped_from_held_in_default() {
    let raw = doc_with_tiers(
        r#"{
            "archive": {"placement": "local", "retention": "30d"}
        }"#,
    );
    let resolved = ConfigDocument::parse(&raw).unwrap().resolve().unwrap();
    assert!(!resolved.tiers.is_default());

    let mapped = resolved.tiers.lookup("archive");
    assert!(matches!(mapped, TierLookup::Mapped(_)));
    assert!(mapped.allows_placement_dependent_operation());
    assert_eq!(mapped.policy().retention_days(), Some(30));
    assert_eq!(mapped.policy().placement, Placement::Local);

    let unknown = resolved.tiers.lookup("missing-tier");
    assert!(matches!(unknown, TierLookup::HeldInDefault(_)));
    assert!(!unknown.allows_placement_dependent_operation());
}

#[test]
fn invalid_tier_retention_or_oversized_tier_id_is_rejected() {
    let bad_ret = doc_with_tiers(r#"{"temp": {"retention": "0d"}}"#);
    assert!(ConfigDocument::parse(&bad_ret).unwrap().resolve().is_err());

    let long_id = "t".repeat(MAX_TIER_ID_LEN + 1);
    let bad_id = doc_with_tiers(&format!(r#"{{"{long_id}": {{"retention": "7d"}}}}"#));
    assert!(ConfigDocument::parse(&bad_id).unwrap().resolve().is_err());
}

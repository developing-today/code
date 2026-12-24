#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_config::{ConfigDocument, ConfigError, MAX_TIER_ID_LEN, Placement, TierPolicy};

fn base_doc() -> ConfigDocument {
    ConfigDocument::parse(
        r#"{
            "schema_version": 1,
            "config_id": "cfg-tiers-val",
            "revision": 1,
            "mode": "single-node",
            "protocol_versions": ["id/2"],
            "ceilings": {"max_hops": 2, "max_bytes": 512, "max_time_ms": 1000, "max_fan_out": 2}
        }"#,
    )
    .unwrap()
}

#[test]
fn tier_id_boundaries_and_invalid_characters() {
    let exact_max = "a".repeat(MAX_TIER_ID_LEN);
    let mut doc = base_doc();
    doc.tiers.insert(exact_max, TierPolicy::default());
    assert!(doc.validate().is_ok());

    let too_long = "a".repeat(MAX_TIER_ID_LEN + 1);
    for bad in [
        String::new(),
        too_long,
        "tier.one".to_owned(),
        "tier/one".to_owned(),
        "tier one".to_owned(),
    ] {
        let mut doc = base_doc();
        doc.tiers.insert(bad.clone(), TierPolicy::default());
        assert!(
            matches!(doc.validate(), Err(ConfigError::InvalidTierId(ref id)) if id == &bad),
            "expected InvalidTierId for {bad:?}"
        );
    }
}

#[test]
fn invalid_retention_and_object_store_placement_without_binding_reject() {
    for bad_ret in ["0d", "-1d", "30", "d", "12h", ""] {
        let mut doc = base_doc();
        doc.tiers.insert(
            "hot".to_owned(),
            TierPolicy {
                placement: Some(Placement::Local),
                retention: Some(bad_ret.to_owned()),
            },
        );
        assert!(
            matches!(
                doc.validate(),
                Err(ConfigError::InvalidTierRetention { .. })
            ),
            "expected InvalidTierRetention for {bad_ret:?}"
        );
    }

    let mut doc = base_doc();
    doc.tiers.insert(
        "cold-obj".to_owned(),
        TierPolicy {
            placement: Some(Placement::ObjectStore),
            retention: Some("90d".to_owned()),
        },
    );
    assert!(matches!(
        doc.validate(),
        Err(ConfigError::TierNeedsObjectStore(ref id)) if id == "cold-obj"
    ));
}

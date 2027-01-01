//! Integration tests for `id-config` advertised storage adapters, fail-closed
//! object-store and unknown-field rejection, and tier placement/retention lookup
//! invariants (`#9111`, `#10178`, `#25105`).

use id_config::{
    ADVERTISED_OBJECT_STORE_ADAPTERS, ADVERTISED_STORE_ADAPTERS, ConfigDocument, DEFAULT_TIER,
    MAX_TIER_ID_LEN, Placement, RETENTION_INDEFINITE, ResolvedStorage, ResolvedTiers,
    SyncParticipation, TierLookup, TierPolicy,
};

const BASE_DOC: &str = r#"{
    "schema_version": 1,
    "config_id": "cfg-cloud-scale-2101z",
    "revision": 1,
    "mode": "single-node",
    "protocol_versions": ["id/2"],
    "ceilings": {
        "max_hops": 3,
        "max_bytes": 1048576,
        "max_time_ms": 5000,
        "max_fan_out": 8
    }
}"#;

#[test]
fn advertised_adapters_and_default_storage_plane_match_build_contract() {
    assert_eq!(ADVERTISED_STORE_ADAPTERS.len(), 1);
    assert_eq!(ADVERTISED_STORE_ADAPTERS[0].name, "redb");
    assert!(ADVERTISED_STORE_ADAPTERS[0].supports_durability("fsync"));
    assert!(!ADVERTISED_STORE_ADAPTERS[0].supports_durability("async"));
    assert!(ADVERTISED_OBJECT_STORE_ADAPTERS.is_empty());

    assert_eq!(SyncParticipation::Full.as_str(), "full");
    assert!(SyncParticipation::Full.is_synced());
    assert_eq!(SyncParticipation::None.as_str(), "none");
    assert!(!SyncParticipation::None.is_synced());

    let defaults = ResolvedStorage::default();
    assert!(defaults.is_default());
    assert!(!defaults.has_object_store());
    assert_eq!(defaults.local_store.adapter, "redb");
    assert_eq!(defaults.local_store.durability, "fsync");
    assert_eq!(
        defaults.local_store.sync_participation,
        SyncParticipation::Full
    );
    assert_eq!(defaults.event_log.adapter, "redb");
    assert_eq!(defaults.event_log.durability, "fsync");
    assert_eq!(
        defaults.event_log.sync_participation,
        SyncParticipation::None
    );
}

#[test]
fn unadvertised_store_adapter_durability_or_object_store_fails_closed() {
    let bad_local_adapter = r#"{
        "schema_version": 1,
        "config_id": "cfg-bad-adapter",
        "revision": 1,
        "mode": "single-node",
        "protocol_versions": ["id/2"],
        "ceilings": {"max_hops": 2, "max_bytes": 512, "max_time_ms": 1000, "max_fan_out": 2},
        "storage": { "local_store": { "adapter": "sqlite" } }
    }"#;
    let doc = match ConfigDocument::parse(bad_local_adapter) {
        Ok(doc) => doc,
        Err(err) => {
            assert!(false, "parse should succeed before resolve check: {err}");
            return;
        }
    };
    assert!(doc.resolve().is_err());

    let bad_durability = r#"{
        "schema_version": 1,
        "config_id": "cfg-bad-durability",
        "revision": 1,
        "mode": "single-node",
        "protocol_versions": ["id/2"],
        "ceilings": {"max_hops": 2, "max_bytes": 512, "max_time_ms": 1000, "max_fan_out": 2},
        "storage": { "event_log": { "adapter": "redb", "durability": "none" } }
    }"#;
    let doc = match ConfigDocument::parse(bad_durability) {
        Ok(doc) => doc,
        Err(err) => {
            assert!(false, "parse should succeed before resolve check: {err}");
            return;
        }
    };
    assert!(doc.resolve().is_err());

    let bad_object_store = r#"{
        "schema_version": 1,
        "config_id": "cfg-bad-obj",
        "revision": 1,
        "mode": "single-node",
        "protocol_versions": ["id/2"],
        "ceilings": {"max_hops": 2, "max_bytes": 512, "max_time_ms": 1000, "max_fan_out": 2},
        "storage": { "object_store": { "adapter": "r2", "retention_class": "warm" } }
    }"#;
    let doc = match ConfigDocument::parse(bad_object_store) {
        Ok(doc) => doc,
        Err(err) => {
            assert!(false, "parse should succeed before resolve check: {err}");
            return;
        }
    };
    assert!(doc.resolve().is_err());
}

#[test]
fn unknown_fields_in_storage_and_tiers_fail_closed_at_parse() {
    let unknown_storage_key = r#"{
        "schema_version": 1,
        "config_id": "cfg-unk-storage",
        "revision": 1,
        "mode": "single-node",
        "protocol_versions": ["id/2"],
        "ceilings": {"max_hops": 2, "max_bytes": 512, "max_time_ms": 1000, "max_fan_out": 2},
        "storage": { "local_store": { "adapter": "redb", "extra_flag": true } }
    }"#;
    assert!(ConfigDocument::parse(unknown_storage_key).is_err());

    let unknown_tier_key = r#"{
        "schema_version": 1,
        "config_id": "cfg-unk-tier",
        "revision": 1,
        "mode": "single-node",
        "protocol_versions": ["id/2"],
        "ceilings": {"max_hops": 2, "max_bytes": 512, "max_time_ms": 1000, "max_fan_out": 2},
        "tiers": { "hot": { "placement": "local", "retention": "7d", "unknown_opt": 1 } }
    }"#;
    assert!(ConfigDocument::parse(unknown_tier_key).is_err());
}

#[test]
fn default_tiers_hold_unknown_identifiers_safely_in_default() {
    assert_eq!(DEFAULT_TIER, "default");
    assert_eq!(RETENTION_INDEFINITE, "indefinite");
    assert_eq!(MAX_TIER_ID_LEN, 64);
    assert_eq!(Placement::Local.as_str(), "local");
    assert!(!Placement::Local.is_object_store());
    assert_eq!(Placement::ObjectStore.as_str(), "object_store");
    assert!(Placement::ObjectStore.is_object_store());

    let tiers = ResolvedTiers::default();
    assert!(tiers.is_default());
    assert!(tiers.default_tier().is_indefinite());
    assert_eq!(tiers.default_tier().retention_days(), None);

    let known = tiers.lookup(DEFAULT_TIER);
    assert!(known.is_mapped());
    assert!(!known.is_held_in_default());
    assert!(known.allows_placement_dependent_operation());

    let unknown = tiers.lookup("cold_archive");
    assert!(matches!(unknown, TierLookup::HeldInDefault(_)));
    assert!(!unknown.is_mapped());
    assert!(unknown.is_held_in_default());
    assert!(!unknown.allows_placement_dependent_operation());
    assert_eq!(unknown.policy(), tiers.default_tier());
}

#[test]
fn custom_tiers_parse_day_retentions_and_reject_invalid_retention_or_id() {
    let mut doc = match ConfigDocument::parse(BASE_DOC) {
        Ok(doc) => doc,
        Err(err) => {
            assert!(false, "expected valid base doc: {err}");
            return;
        }
    };
    doc.tiers.insert(
        "hot_1d".to_owned(),
        TierPolicy {
            placement: Some(Placement::Local),
            retention: Some("1d".to_owned()),
        },
    );
    doc.tiers.insert(
        "warm_90d".to_owned(),
        TierPolicy {
            placement: Some(Placement::Local),
            retention: Some("90d".to_owned()),
        },
    );

    let resolved = match doc.resolve() {
        Ok(res) => res,
        Err(err) => {
            assert!(false, "expected valid custom tiers resolution: {err}");
            return;
        }
    };
    assert!(!resolved.tiers.is_default());
    assert_eq!(
        resolved.tiers.lookup("hot_1d").policy().retention_days(),
        Some(1)
    );
    assert!(!resolved.tiers.lookup("hot_1d").policy().is_indefinite());
    assert_eq!(
        resolved.tiers.lookup("warm_90d").policy().retention_days(),
        Some(90)
    );

    // Zero-day retention and oversized tier IDs must fail closed.
    for bad_retention in ["0d", "-5d", "30h", "forever", ""] {
        let mut bad_doc = match ConfigDocument::parse(BASE_DOC) {
            Ok(d) => d,
            Err(err) => {
                assert!(false, "expected valid base doc: {err}");
                return;
            }
        };
        bad_doc.tiers.insert(
            "bad".to_owned(),
            TierPolicy {
                placement: Some(Placement::Local),
                retention: Some(bad_retention.to_owned()),
            },
        );
        assert!(
            bad_doc.resolve().is_err(),
            "expected rejection for retention {bad_retention:?}"
        );
    }

    let mut long_id_doc = match ConfigDocument::parse(BASE_DOC) {
        Ok(d) => d,
        Err(err) => {
            assert!(false, "expected valid base doc: {err}");
            return;
        }
    };
    long_id_doc.tiers.insert(
        "t".repeat(MAX_TIER_ID_LEN + 1),
        TierPolicy {
            placement: Some(Placement::Local),
            retention: Some("7d".to_owned()),
        },
    );
    assert!(long_id_doc.resolve().is_err());
}

#[test]
fn object_store_tier_placement_requires_bound_object_store() {
    let mut doc = match ConfigDocument::parse(BASE_DOC) {
        Ok(doc) => doc,
        Err(err) => {
            assert!(false, "expected valid base doc: {err}");
            return;
        }
    };
    doc.tiers.insert(
        "cold_bucket".to_owned(),
        TierPolicy {
            placement: Some(Placement::ObjectStore),
            retention: Some("365d".to_owned()),
        },
    );
    assert!(doc.resolve().is_err());
}

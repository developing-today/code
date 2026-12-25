#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_config::{
    AdapterCapabilities, AdapterSet, CONFIG_SCHEMA_VERSION, ConfigDocument, Rollout, RolloutError,
    SyncScope, Tier,
};

fn doc_rev(config_id: &str, rev: u64) -> ConfigDocument {
    let raw = format!(
        r#"{{
  "schema_version": {CONFIG_SCHEMA_VERSION},
  "config_id": "{config_id}",
  "revision": {rev},
  "mode": "single-node",
  "protocol_versions": ["id/1.0"],
  "ceilings": {{ "max_hops": 4, "max_bytes": 1048576, "max_time_ms": 5000, "max_fan_out": 4 }}
}}"#
    );
    ConfigDocument::parse(&raw).unwrap()
}

fn permissive_adapters() -> AdapterSet {
    AdapterSet::new(vec![AdapterCapabilities {
        adapter_id: "iroh".to_owned(),
        protocol_versions: vec!["id/1.0".to_owned()],
        sync_scopes: vec![SyncScope::Metadata, SyncScope::Full],
        tiers: vec![Tier::Cold, Tier::Warm, Tier::Hot],
        max_payload_bytes: 2_097_152,
    }])
}

#[test]
fn rollout_stage_commit_and_previous_retention() {
    let adapters = permissive_adapters();
    let mut rollout = Rollout::new();
    assert!(rollout.active().is_none());
    assert!(matches!(rollout.commit(), Err(RolloutError::NothingStaged)));

    let rec1 = rollout.stage(&doc_rev("cfg-roll", 1), &adapters).unwrap();
    assert_eq!(rec1.revision(), 1);
    assert!(matches!(
        rollout.stage(&doc_rev("cfg-roll", 2), &adapters),
        Err(RolloutError::AlreadyStaged { revision: 1 })
    ));

    let active1 = rollout.commit().unwrap();
    assert_eq!(active1.revision(), 1);
    assert!(rollout.previous().is_none());

    rollout.stage(&doc_rev("cfg-roll", 2), &adapters).unwrap();
    let active2 = rollout.commit().unwrap();
    assert_eq!(active2.revision(), 2);
    assert_eq!(rollout.previous().unwrap().revision(), 1);
}

#[test]
fn rollout_rejects_config_id_mismatch_and_non_advancing_revision() {
    let adapters = permissive_adapters();
    let mut rollout = Rollout::new();
    rollout.stage(&doc_rev("cfg-a", 5), &adapters).unwrap();
    rollout.commit().unwrap();

    assert!(matches!(
        rollout.stage(&doc_rev("cfg-b", 6), &adapters),
        Err(RolloutError::ConfigIdMismatch { .. })
    ));
    assert!(matches!(
        rollout.stage(&doc_rev("cfg-a", 5), &adapters),
        Err(RolloutError::RevisionNotAdvanced { .. })
    ));
}

#[test]
fn rollout_abort_staged_clears_slot_without_activating() {
    let adapters = permissive_adapters();
    let mut rollout = Rollout::new();
    rollout.stage(&doc_rev("cfg-abort", 1), &adapters).unwrap();
    let discarded = rollout.abort_staged().unwrap();
    assert_eq!(discarded.revision(), 1);
    assert!(rollout.staged().is_none());
    assert!(rollout.active().is_none());
}

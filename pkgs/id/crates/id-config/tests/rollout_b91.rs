#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_config::{
    AdapterCapabilities, AdapterSet, ConfigDocument, Rollout, RolloutError, SyncScope, Tier,
};

fn doc_rev(revision: u64, mode: &str) -> ConfigDocument {
    let raw = format!(
        r#"{{
            "schema_version": 1,
            "config_id": "cfg-rollout-b91",
            "revision": {revision},
            "mode": "{mode}",
            "protocol_versions": ["id/2"],
            "ceilings": {{"max_hops": 4, "max_bytes": 4096, "max_time_ms": 5000, "max_fan_out": 4}}
        }}"#
    );
    serde_json::from_str(&raw).expect("valid JSON")
}

fn full_adapters() -> AdapterSet {
    AdapterSet::new(vec![AdapterCapabilities {
        adapter_id: "iroh-main".to_owned(),
        protocol_versions: vec!["id/2".to_owned()],
        sync_scopes: vec![SyncScope::Metadata, SyncScope::Full],
        tiers: vec![Tier::Cold, Tier::Warm, Tier::Hot],
        max_payload_bytes: 65_536,
    }])
}

#[test]
fn rollout_stages_commits_and_rolls_back_to_prior_revision() {
    let adapters = full_adapters();
    let mut rollout = Rollout::new();
    assert!(rollout.active().is_none());

    let rev1 = rollout
        .stage(&doc_rev(1, "single-node"), &adapters)
        .expect("stage r1");
    assert!(rollout.staged().is_some());
    let active1 = rollout.commit().expect("commit r1");
    assert_eq!(active1.digest(), rev1.digest());

    let rev2 = rollout
        .stage(&doc_rev(2, "hosted-tenant"), &adapters)
        .expect("stage r2");
    let active2 = rollout.commit().expect("commit r2");
    assert_eq!(active2.digest(), rev2.digest());
    assert_eq!(
        rollout.previous().expect("previous").digest(),
        rev1.digest()
    );

    let outcome = rollout.rollback().expect("rollback to r1");
    assert_eq!(outcome.restored.digest(), rev1.digest());
    assert_eq!(outcome.superseded.digest(), rev2.digest());
}

#[test]
fn rollout_rejects_capability_mismatch_and_leaves_active_untouched() {
    let good = full_adapters();
    let mut rollout = Rollout::new();
    rollout
        .stage(&doc_rev(1, "single-node"), &good)
        .expect("stage r1");
    let active1 = rollout.commit().expect("commit r1");

    let tight = AdapterSet::new(vec![AdapterCapabilities {
        adapter_id: "small-adapter".to_owned(),
        protocol_versions: vec!["id/2".to_owned()],
        sync_scopes: vec![SyncScope::Metadata, SyncScope::Full],
        tiers: vec![Tier::Cold, Tier::Warm, Tier::Hot],
        max_payload_bytes: 512,
    }]);
    let err = rollout
        .stage(&doc_rev(2, "hosted-tenant"), &tight)
        .expect_err("payload mismatch must fail");
    assert!(matches!(err, RolloutError::Capability(_)));
    assert!(rollout.staged().is_none());
    assert_eq!(
        rollout.active().expect("still r1").digest(),
        active1.digest()
    );
}

#[test]
fn rollout_enforces_strictly_advancing_revisions_and_single_stage_slot() {
    let adapters = full_adapters();
    let mut rollout = Rollout::new();
    rollout
        .stage(&doc_rev(2, "single-node"), &adapters)
        .expect("stage r2");
    assert!(matches!(
        rollout.stage(&doc_rev(3, "single-node"), &adapters),
        Err(RolloutError::AlreadyStaged { revision: 2 })
    ));
    rollout.commit().expect("commit r2");

    assert!(matches!(
        rollout.stage(&doc_rev(2, "hosted-tenant"), &adapters),
        Err(RolloutError::RevisionNotAdvanced { .. })
    ));
    assert!(rollout.abort_staged().is_none());
}

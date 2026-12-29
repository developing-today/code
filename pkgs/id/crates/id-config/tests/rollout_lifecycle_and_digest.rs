#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_config::{
    AdapterCapabilities, AdapterSet, ConfigDocument, Rollout, RolloutError, SyncScope, Tier,
    resolved_digest,
};

fn doc(config_id: &str, revision: u64) -> ConfigDocument {
    ConfigDocument::parse(&format!(
        r#"{{
            "schema_version": 1,
            "config_id": "{config_id}",
            "revision": {revision},
            "mode": "single-node",
            "protocol_versions": ["id/2"],
            "ceilings": {{"max_hops": 4, "max_bytes": 1024, "max_time_ms": 5000, "max_fan_out": 4}}
        }}"#
    ))
    .unwrap()
}

fn permissive_set() -> AdapterSet {
    AdapterSet::new(vec![AdapterCapabilities {
        adapter_id: "iroh".to_owned(),
        protocol_versions: vec!["id/2".to_owned()],
        sync_scopes: vec![SyncScope::Metadata, SyncScope::Full],
        tiers: vec![Tier::Cold, Tier::Warm, Tier::Hot],
        max_payload_bytes: 8_192,
    }])
}

#[test]
fn stage_commit_abort_and_single_slot_guards() {
    let set = permissive_set();
    let mut rollout = Rollout::new();
    assert!(rollout.active().is_none());
    assert!(rollout.previous().is_none());
    assert!(rollout.staged().is_none());
    assert!(matches!(rollout.commit(), Err(RolloutError::NothingStaged)));

    let d1 = doc("cfg-roll", 1);
    let staged = rollout.stage(&d1, &set).unwrap();
    assert_eq!(staged.config_id(), "cfg-roll");
    assert_eq!(staged.revision(), 1);
    assert_eq!(staged.digest(), resolved_digest(staged.config()).unwrap());
    assert!(staged.provenance().contains_key("max_hops"));

    // Second stage while occupied rejects.
    assert!(matches!(
        rollout.stage(&doc("cfg-roll", 2), &set),
        Err(RolloutError::AlreadyStaged { revision: 1 })
    ));

    // Abort clears staged slot.
    let discarded = rollout.abort_staged().unwrap();
    assert_eq!(discarded.revision(), 1);
    assert!(rollout.staged().is_none());

    // Re-stage and commit rev 1, then rev 2.
    rollout.stage(&d1, &set).unwrap();
    let active1 = rollout.commit().unwrap();
    assert_eq!(active1.revision(), 1);
    assert!(rollout.previous().is_none());

    rollout.stage(&doc("cfg-roll", 2), &set).unwrap();
    let active2 = rollout.commit().unwrap();
    assert_eq!(active2.revision(), 2);
    assert_eq!(rollout.previous().unwrap().revision(), 1);
}

#[test]
fn config_id_mismatch_and_high_water_revision_monotonicity() {
    let set = permissive_set();
    let mut rollout = Rollout::new();
    rollout.stage(&doc("cfg-a", 1), &set).unwrap();
    rollout.commit().unwrap();
    rollout.stage(&doc("cfg-a", 2), &set).unwrap();
    rollout.commit().unwrap();

    // Different config_id rejected.
    assert!(matches!(
        rollout.stage(&doc("cfg-b", 3), &set),
        Err(RolloutError::ConfigIdMismatch { .. })
    ));

    // Roll back to rev 1; staging rev 2 still fails because highest_committed is 2.
    rollout.rollback().unwrap();
    assert_eq!(rollout.active().unwrap().revision(), 1);
    assert!(matches!(
        rollout.stage(&doc("cfg-a", 2), &set),
        Err(RolloutError::RevisionNotAdvanced {
            active: 1,
            highest_committed: 2,
            candidate: 2,
        })
    ));

    // Rev 3 advances past high-water mark 2.
    assert!(rollout.stage(&doc("cfg-a", 3), &set).is_ok());
}

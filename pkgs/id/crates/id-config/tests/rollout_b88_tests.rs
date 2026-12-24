#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_config::rollout::{
    AdapterCapabilities, AdapterSet, ExternalEffect, Rollout, RolloutError, resolved_digest,
};
use id_config::{ConfigDocument, SyncScope, Tier};

fn doc_rev(revision: u64, max_hops: u32) -> ConfigDocument {
    let raw = format!(
        r#"{{
            "schema_version": 1,
            "config_id": "cfg-rollout-b88",
            "revision": {revision},
            "mode": "single-node",
            "protocol_versions": ["id/1"],
            "ceilings": {{"max_hops": {max_hops}, "max_bytes": 4096, "max_time_ms": 2000, "max_fan_out": 4}}
        }}"#
    );
    ConfigDocument::parse(&raw).unwrap()
}

fn permissive_adapters() -> AdapterSet {
    AdapterSet::new(vec![AdapterCapabilities {
        adapter_id: "iroh-v1".to_owned(),
        protocol_versions: vec!["id/1".to_owned()],
        sync_scopes: vec![SyncScope::Metadata, SyncScope::Full],
        tiers: vec![Tier::Cold, Tier::Warm, Tier::Hot],
        max_payload_bytes: 65_536,
    }])
}

#[test]
fn rollout_stage_commit_and_abort_lifecycle() {
    let adapters = permissive_adapters();
    let mut rollout = Rollout::new();
    assert!(rollout.active().is_none());
    assert!(rollout.staged().is_none());
    assert!(matches!(rollout.commit(), Err(RolloutError::NothingStaged)));

    let staged = rollout.stage(&doc_rev(1, 2), &adapters).unwrap();
    assert_eq!(staged.revision(), 1);
    assert_eq!(staged.config_id(), "cfg-rollout-b88");
    assert_eq!(staged.digest(), resolved_digest(staged.config()).unwrap());
    assert!(matches!(
        rollout.stage(&doc_rev(2, 2), &adapters),
        Err(RolloutError::AlreadyStaged { revision: 1 })
    ));

    let aborted = rollout.abort_staged();
    assert!(aborted.is_some());
    assert!(rollout.staged().is_none());

    rollout.stage(&doc_rev(1, 2), &adapters).unwrap();
    let committed = rollout.commit().unwrap();
    assert_eq!(committed.revision(), 1);
    assert_eq!(rollout.active().unwrap().revision(), 1);
}

#[test]
fn rollout_rollback_restores_previous_and_reports_effects() {
    let adapters = permissive_adapters();
    let mut rollout = Rollout::new();

    rollout.stage(&doc_rev(1, 2), &adapters).unwrap();
    rollout.commit().unwrap();
    rollout.stage(&doc_rev(2, 3), &adapters).unwrap();
    rollout.commit().unwrap();

    rollout
        .record_effect(ExternalEffect {
            effect_id: "eff-1".to_owned(),
            description: "notified peer".to_owned(),
            reversible: false,
            compensating_operation: Some("send-revoke".to_owned()),
        })
        .unwrap();
    rollout
        .record_effect(ExternalEffect {
            effect_id: "eff-2".to_owned(),
            description: "warmed cache".to_owned(),
            reversible: true,
            compensating_operation: None,
        })
        .unwrap();

    let outcome = rollout.rollback().unwrap();
    assert_eq!(outcome.restored.revision(), 1);
    assert_eq!(outcome.superseded.revision(), 2);
    assert_eq!(outcome.irreversible_effects.len(), 1);
    assert_eq!(
        outcome.compensations_required,
        vec!["send-revoke".to_owned()]
    );
    assert_eq!(outcome.reversible_effects.len(), 1);
}

#[test]
fn rollout_rejects_incompatible_adapter_payload_ceiling() {
    let tiny_adapters = AdapterSet::new(vec![AdapterCapabilities {
        adapter_id: "tiny".to_owned(),
        protocol_versions: vec!["id/1".to_owned()],
        sync_scopes: vec![SyncScope::Metadata, SyncScope::Full],
        tiers: vec![Tier::Cold, Tier::Warm, Tier::Hot],
        max_payload_bytes: 64,
    }]);
    let mut rollout = Rollout::new();
    let err = rollout.stage(&doc_rev(1, 2), &tiny_adapters).unwrap_err();
    assert!(matches!(err, RolloutError::Capability(_)));
}

#[test]
fn rollout_rejects_rollback_without_previous_revision() {
    let mut rollout = Rollout::new();
    assert!(matches!(
        rollout.rollback(),
        Err(RolloutError::NoPreviousRevision)
    ));
}

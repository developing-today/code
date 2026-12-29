#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Integration tests for `id_config::rollout` (Refs #10192).

use id_config::rollout::{
    AdapterCapabilities, AdapterSet, ExternalEffect, Rollout, RolloutError, resolved_digest,
};
use id_config::{ConfigDocument, SyncScope, Tier};

fn doc_at_revision(rev: u64, tier: &str) -> ConfigDocument {
    let raw = format!(
        r#"{{
            "schema_version": 1,
            "config_id": "rollout-node",
            "revision": {rev},
            "mode": "hosted-tenant",
            "protocol_versions": ["id/2"],
            "ceilings": {{"max_hops": 4, "max_bytes": 65536, "max_time_ms": 5000, "max_fan_out": 8}},
            "behavior": {{"tier": "{tier}"}}
        }}"#
    );
    ConfigDocument::parse(&raw).expect("valid doc")
}

fn capable_adapters() -> AdapterSet {
    AdapterSet::new(vec![AdapterCapabilities {
        adapter_id: "iroh-v2".to_owned(),
        protocol_versions: vec!["id/2".to_owned()],
        sync_scopes: vec![SyncScope::Full, SyncScope::Metadata],
        tiers: vec![Tier::Cold, Tier::Warm, Tier::Hot],
        max_payload_bytes: 131_072,
    }])
}

#[test]
fn rollout_stage_commit_and_digest_match() {
    let adapters = capable_adapters();
    let mut rollout = Rollout::new();
    let doc1 = doc_at_revision(1, "warm");

    let staged = rollout.stage(&doc1, &adapters).expect("stage succeeds");
    assert_eq!(staged.revision(), 1);
    assert_eq!(
        staged.digest(),
        resolved_digest(staged.config()).expect("digest")
    );
    assert!(rollout.staged().is_some());
    assert!(rollout.active().is_none());

    let committed = rollout.commit().expect("commit succeeds");
    assert_eq!(committed.revision(), 1);
    assert_eq!(rollout.active().map(|r| r.revision()), Some(1));
    assert!(rollout.staged().is_none());
}

#[test]
fn rollout_rollback_restores_previous_and_names_irreversible_effects() {
    let adapters = capable_adapters();
    let mut rollout = Rollout::new();
    rollout
        .stage(&doc_at_revision(1, "warm"), &adapters)
        .expect("stage r1");
    rollout.commit().expect("commit r1");

    rollout
        .stage(&doc_at_revision(2, "hot"), &adapters)
        .expect("stage r2");
    rollout.commit().expect("commit r2");

    rollout
        .record_effect(ExternalEffect {
            effect_id: "eff-1".to_owned(),
            description: "notified external peer".to_owned(),
            reversible: false,
            compensating_operation: Some("send-retraction".to_owned()),
        })
        .expect("record effect");

    let outcome = rollout.rollback().expect("rollback succeeds");
    assert_eq!(outcome.restored.revision(), 1);
    assert_eq!(outcome.superseded.revision(), 2);
    assert_eq!(outcome.irreversible_effects.len(), 1);
    assert_eq!(outcome.compensations_required, vec!["send-retraction"]);
}

#[test]
fn rollout_rejects_second_stage_while_staged_and_rejects_under_capable_adapter() {
    let adapters = capable_adapters();
    let mut rollout = Rollout::new();
    rollout
        .stage(&doc_at_revision(1, "warm"), &adapters)
        .expect("stage r1");
    assert!(matches!(
        rollout.stage(&doc_at_revision(2, "hot"), &adapters),
        Err(RolloutError::AlreadyStaged { revision: 1 })
    ));
    assert!(rollout.abort_staged().is_some());

    let weak = AdapterSet::new(vec![AdapterCapabilities {
        adapter_id: "tiny".to_owned(),
        protocol_versions: vec!["id/2".to_owned()],
        sync_scopes: vec![SyncScope::Full],
        tiers: vec![Tier::Warm],
        max_payload_bytes: 1024,
    }]);
    assert!(matches!(
        rollout.stage(&doc_at_revision(1, "warm"), &weak),
        Err(RolloutError::Capability(_))
    ));
}

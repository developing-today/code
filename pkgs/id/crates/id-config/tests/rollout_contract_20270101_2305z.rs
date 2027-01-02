//! Integration contract tests for `id_config::rollout` (Refs #10217).
//!
//! Covers deterministic `resolved_digest`, `AdapterSet` capability validation,
//! two-phase `stage`/`commit`/`abort_staged` transitions, and `rollback`
//! accounting for irreversible effects without claiming rollback fiction.

use id_config::{
    AdapterCapabilities, AdapterSet, ConfigDocument, ExternalEffect, Rollout, SyncScope, Tier,
    resolved_digest,
};

fn doc_json(config_id: &str, revision: u64, tier: &str, max_bytes: u64) -> String {
    format!(
        r#"{{
            "schema_version": 1,
            "config_id": "{config_id}",
            "revision": {revision},
            "mode": "single-node",
            "protocol_versions": ["id/2"],
            "ceilings": {{
                "max_hops": 2,
                "max_bytes": {max_bytes},
                "max_time_ms": 1000,
                "max_fan_out": 2
            }},
            "behavior": {{
                "tier": "{tier}"
            }}
        }}"#
    )
}

fn adapter_set(max_payload_bytes: u64) -> AdapterSet {
    AdapterSet::new(vec![AdapterCapabilities {
        adapter_id: "store-primary".to_owned(),
        protocol_versions: vec!["id/2".to_owned()],
        sync_scopes: vec![SyncScope::Metadata, SyncScope::Full],
        tiers: vec![Tier::Cold, Tier::Warm, Tier::Hot],
        max_payload_bytes,
    }])
}

#[test]
fn resolved_digest_is_deterministic_for_identical_documents() {
    let raw = doc_json("cfg-digest", 1, "cold", 4096);
    let r1 = ConfigDocument::parse(&raw)
        .and_then(|d| d.resolve())
        .and_then(|c| resolved_digest(&c));
    let r2 = ConfigDocument::parse(&raw)
        .and_then(|d| d.resolve())
        .and_then(|c| resolved_digest(&c));
    assert!(r1.is_ok());
    assert_eq!(r1.ok(), r2.ok());
}

#[test]
fn rollout_stage_abort_commit_and_rollback_track_irreversible_effects() {
    let mut rollout = Rollout::new();
    assert!(rollout.active().is_none());
    assert!(rollout.previous().is_none());
    assert!(!rollout.has_staged());
    assert!(!rollout.can_rollback());
    assert_eq!(rollout.highest_committed(), None);

    let set = adapter_set(8192);
    assert_eq!(set.adapters().len(), 1);

    if let Ok(doc1) = ConfigDocument::parse(&doc_json("cfg-rollout", 1, "cold", 4096)) {
        assert!(rollout.stage(&doc1, &set).is_ok());
        assert!(rollout.has_staged());
        assert!(rollout.abort_staged().is_some());
        assert!(!rollout.has_staged());

        assert!(rollout.stage(&doc1, &set).is_ok());
        let committed1 = rollout.commit();
        assert!(committed1.is_ok());
        assert_eq!(rollout.highest_committed(), Some(1));
        assert!(!rollout.can_rollback());
    } else {
        assert!(false);
    }

    if let Ok(doc2) = ConfigDocument::parse(&doc_json("cfg-rollout", 2, "warm", 4096)) {
        assert!(rollout.stage(&doc2, &set).is_ok());
        assert!(rollout.commit().is_ok());
        assert_eq!(rollout.highest_committed(), Some(2));
        assert!(rollout.can_rollback());

        let eff = rollout.record_effect(ExternalEffect {
            effect_id: "eff-1".to_owned(),
            description: "published schema migration".to_owned(),
            reversible: false,
            compensating_operation: Some("run inverse migration".to_owned()),
        });
        assert!(eff.is_ok());
        assert_eq!(rollout.active_effect_count(), 1);

        let rolled = rollout.rollback();
        assert!(rolled.is_ok());
        if let Ok(outcome) = rolled {
            assert_eq!(outcome.restored.revision(), 1);
            assert_eq!(outcome.superseded.revision(), 2);
            assert!(outcome.has_irreversible_effects());
            assert!(outcome.requires_compensation());
            assert_eq!(outcome.compensations_required.len(), 1);
        }
    } else {
        assert!(false);
    }
}

#[test]
fn rollout_rejects_adapter_payload_mismatch_without_activating() {
    let mut rollout = Rollout::new();
    let too_small = adapter_set(1024);
    if let Ok(doc) = ConfigDocument::parse(&doc_json("cfg-cap", 1, "cold", 4096)) {
        assert!(rollout.stage(&doc, &too_small).is_err());
        assert!(!rollout.has_staged());
        assert!(rollout.active().is_none());
    } else {
        assert!(false);
    }
}

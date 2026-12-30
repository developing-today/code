#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_config::rollout::{
    AdapterCapabilities, AdapterSet, ExternalEffect, Rollout, resolved_digest,
};
use id_config::{ConfigDocument, SyncScope, Tier};

fn sample_document(revision: u64) -> ConfigDocument {
    let json = format!(
        r#"{{
            "schema_version": 1,
            "config_id": "cfg-b82-rollout",
            "revision": {revision},
            "mode": "hosted-tenant",
            "protocol_versions": ["id/1"],
            "ceilings": {{
                "max_hops": 4,
                "max_bytes": 65536,
                "max_time_ms": 5000,
                "max_fan_out": 8
            }}
        }}"#
    );
    ConfigDocument::parse(&json).unwrap()
}

fn sample_resolved(revision: u64) -> id_config::ResolvedConfig {
    let json = format!(
        r#"{{
            "schema_version": 1,
            "config_id": "cfg-b82-rollout",
            "revision": {revision},
            "mode": "hosted-tenant",
            "protocol_versions": ["id/1"],
            "ceilings": {{
                "max_hops": 4,
                "max_bytes": 65536,
                "max_time_ms": 5000,
                "max_fan_out": 8
            }}
        }}"#
    );
    ConfigDocument::parse(&json).unwrap().resolve().unwrap()
}

fn matching_adapters() -> AdapterSet {
    AdapterSet::new(vec![AdapterCapabilities {
        adapter_id: "iroh-main".to_owned(),
        protocol_versions: vec!["id/1".to_owned()],
        sync_scopes: vec![SyncScope::Metadata, SyncScope::Full],
        tiers: vec![Tier::Cold, Tier::Warm, Tier::Hot],
        max_payload_bytes: 1_048_576,
    }])
}

#[test]
fn resolved_digest_is_deterministic_and_revision_sensitive() {
    let r1 = sample_resolved(1);
    let r2 = sample_resolved(2);
    assert_eq!(resolved_digest(&r1).unwrap(), resolved_digest(&r1).unwrap());
    assert_ne!(resolved_digest(&r1).unwrap(), resolved_digest(&r2).unwrap());
}

#[test]
fn rollout_stage_commit_and_abort_lifecycle() {
    let adapters = matching_adapters();
    assert_eq!(adapters.adapters().len(), 1);

    let mut rollout = Rollout::new();
    assert!(rollout.active().is_none());
    assert!(rollout.staged().is_none());

    rollout.stage(&sample_document(1), &adapters).unwrap();
    assert!(rollout.staged().is_some());
    let aborted = rollout.abort_staged();
    assert!(aborted.is_some());
    assert!(rollout.staged().is_none());

    rollout.stage(&sample_document(1), &adapters).unwrap();
    let rec = rollout.commit().unwrap();
    assert_eq!(rec.revision(), 1);
    assert_eq!(rec.config_id(), "cfg-b82-rollout");
    assert_eq!(rollout.active().unwrap().revision(), 1);
}

#[test]
fn rollout_rollback_reports_irreversible_effects() {
    let adapters = matching_adapters();
    let mut rollout = Rollout::new();

    rollout.stage(&sample_document(1), &adapters).unwrap();
    rollout.commit().unwrap();

    rollout.stage(&sample_document(2), &adapters).unwrap();
    rollout.commit().unwrap();

    rollout
        .record_effect(ExternalEffect {
            effect_id: "eff-1".to_owned(),
            description: "notified remote peer".to_owned(),
            reversible: false,
            compensating_operation: Some("send-retraction".to_owned()),
        })
        .unwrap();

    let outcome = rollout.rollback().unwrap();
    assert_eq!(outcome.restored.revision(), 1);
    assert_eq!(outcome.superseded.revision(), 2);
    assert_eq!(outcome.irreversible_effects.len(), 1);
    assert_eq!(outcome.compensations_required, vec!["send-retraction"]);
    assert!(outcome.reversible_effects.is_empty());
}

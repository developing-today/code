#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_config::{
    AdapterCapabilities, AdapterSet, CONFIG_SCHEMA_VERSION, ConfigDocument, ExternalEffect,
    Rollout, RolloutError, SyncScope, Tier,
};

fn doc_rev(revision: u64) -> ConfigDocument {
    let raw = format!(
        r#"{{
            "schema_version": {CONFIG_SCHEMA_VERSION},
            "config_id": "cfg-rollout-b86",
            "revision": {revision},
            "mode": "single-node",
            "protocol_versions": ["id/1.0"],
            "ceilings": {{
                "max_hops": 2,
                "max_bytes": 4096,
                "max_time_ms": 3000,
                "max_fan_out": 4
            }}
        }}"#
    );
    ConfigDocument::parse(&raw).expect("valid doc")
}

fn capable_adapters() -> AdapterSet {
    AdapterSet::new(vec![AdapterCapabilities {
        adapter_id: "default-adapter".to_owned(),
        protocol_versions: vec!["id/1.0".to_owned()],
        sync_scopes: vec![SyncScope::Metadata, SyncScope::Full],
        tiers: vec![Tier::Cold, Tier::Warm, Tier::Hot],
        max_payload_bytes: 65_536,
    }])
}

#[test]
fn stage_commit_and_abort_staged_manage_active_revision() {
    let adapters = capable_adapters();
    let mut rollout = Rollout::new();

    assert!(matches!(rollout.commit(), Err(RolloutError::NothingStaged)));

    rollout.stage(&doc_rev(1), &adapters).expect("stage rev 1");
    assert!(matches!(
        rollout.stage(&doc_rev(2), &adapters),
        Err(RolloutError::AlreadyStaged { revision: 1 })
    ));

    rollout.abort_staged();
    rollout
        .stage(&doc_rev(1), &adapters)
        .expect("restage rev 1");
    let committed = rollout.commit().expect("commit rev 1");
    assert_eq!(committed.revision(), 1);
    assert_eq!(committed.config_id(), "cfg-rollout-b86");
}

#[test]
fn rollback_restores_previous_revision_and_surfaces_reversible_effects() {
    let adapters = capable_adapters();
    let mut rollout = Rollout::new();

    rollout.stage(&doc_rev(1), &adapters).unwrap();
    rollout.commit().unwrap();

    rollout.stage(&doc_rev(2), &adapters).unwrap();
    rollout.commit().unwrap();

    rollout
        .record_effect(ExternalEffect {
            effect_id: "eff-1".to_owned(),
            description: "opened listener".to_owned(),
            reversible: true,
            compensating_operation: Some("close listener".to_owned()),
        })
        .expect("record effect");

    let outcome = rollout.rollback().expect("rollback to rev 1");
    assert_eq!(outcome.restored.revision(), 1);
    assert_eq!(outcome.superseded.revision(), 2);
    assert_eq!(outcome.reversible_effects.len(), 1);
    assert_eq!(outcome.reversible_effects[0].effect_id, "eff-1");
}

#[test]
fn staging_non_advancing_revision_after_rollback_is_rejected() {
    let adapters = capable_adapters();
    let mut rollout = Rollout::new();

    rollout.stage(&doc_rev(1), &adapters).unwrap();
    rollout.commit().unwrap();
    rollout.stage(&doc_rev(2), &adapters).unwrap();
    rollout.commit().unwrap();
    rollout.rollback().unwrap();

    let err = rollout.stage(&doc_rev(2), &adapters).unwrap_err();
    assert!(matches!(
        err,
        RolloutError::RevisionNotAdvanced {
            active: 1,
            highest_committed: 2,
            candidate: 2,
        }
    ));
}

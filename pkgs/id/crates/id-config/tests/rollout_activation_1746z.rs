#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_config::{
    AdapterCapabilities, AdapterSet, CONFIG_SCHEMA_VERSION, ConfigDocument, ExternalEffect,
    Rollout, RolloutError, SyncScope, Tier, resolved_digest,
};

fn doc_json(config_id: &str, revision: u64, max_bytes: u64) -> String {
    format!(
        r#"{{
  "schema_version": {CONFIG_SCHEMA_VERSION},
  "config_id": "{config_id}",
  "revision": {revision},
  "mode": "single-node",
  "protocol_versions": ["id/1.0"],
  "ceilings": {{
    "max_hops": 4,
    "max_bytes": {max_bytes},
    "max_time_ms": 5000,
    "max_fan_out": 4
  }}
}}"#
    )
}

fn permissive_adapters(max_payload_bytes: u64) -> AdapterSet {
    AdapterSet::new(vec![AdapterCapabilities {
        adapter_id: "edge-quic".to_owned(),
        protocol_versions: vec!["id/1.0".to_owned()],
        sync_scopes: vec![SyncScope::Metadata, SyncScope::Full],
        tiers: vec![Tier::Cold, Tier::Warm, Tier::Hot],
        max_payload_bytes,
    }])
}

#[test]
fn two_phase_stage_commit_and_symmetric_rollback_preserve_digests_and_effects() {
    let mut rollout = Rollout::new();
    let adapters = permissive_adapters(2_097_152);

    assert!(rollout.active().is_none());
    assert!(!rollout.has_staged());
    assert!(!rollout.can_rollback());

    let doc_v1 = ConfigDocument::parse(&doc_json("cfg-fleet", 1, 524_288)).unwrap();
    let expected_v1_digest = resolved_digest(&doc_v1.resolve().unwrap()).unwrap();
    let staged_v1 = rollout.stage(&doc_v1, &adapters).unwrap();
    assert!(rollout.has_staged());
    assert_eq!(staged_v1.digest(), expected_v1_digest);

    // Single-slot staging rejects a second stage until committed or aborted.
    let doc_v2 = ConfigDocument::parse(&doc_json("cfg-fleet", 2, 1_048_576)).unwrap();
    assert!(matches!(
        rollout.stage(&doc_v2, &adapters),
        Err(RolloutError::AlreadyStaged { revision: 1 })
    ));

    let active_v1 = rollout.commit().unwrap();
    assert_eq!(active_v1.revision(), 1);
    assert_eq!(rollout.highest_committed(), Some(1));
    assert!(!rollout.can_rollback());

    // Stage and commit revision 2.
    rollout.stage(&doc_v2, &adapters).unwrap();
    let active_v2 = rollout.commit().unwrap();
    assert_eq!(active_v2.revision(), 2);
    assert!(rollout.can_rollback());

    // Record one irreversible and one reversible external effect under revision 2.
    rollout
        .record_effect(ExternalEffect {
            effect_id: "eff-dns-cutover".to_owned(),
            description: "Updated fleet relay DNS weights".to_owned(),
            reversible: false,
            compensating_operation: Some("restore-relay-dns-weights".to_owned()),
        })
        .unwrap();
    rollout
        .record_effect(ExternalEffect {
            effect_id: "eff-cache-warm".to_owned(),
            description: "Prewarmed edge cache".to_owned(),
            reversible: true,
            compensating_operation: None,
        })
        .unwrap();
    assert_eq!(rollout.active_effect_count(), 2);

    // Rollback restores revision 1 and reports revision 2's irreversible effects honestly.
    let outcome = rollout.rollback().unwrap();
    assert_eq!(outcome.restored.revision(), 1);
    assert_eq!(outcome.restored.digest(), expected_v1_digest);
    assert_eq!(outcome.superseded.revision(), 2);
    assert!(outcome.has_irreversible_effects());
    assert!(outcome.requires_compensation());
    assert_eq!(
        outcome.compensations_required,
        vec!["restore-relay-dns-weights".to_owned()]
    );
    assert_eq!(outcome.reversible_effects.len(), 1);
}

#[test]
fn capability_mismatch_and_non_advancing_revision_fail_closed() {
    let mut rollout = Rollout::new();
    let full_adapters = permissive_adapters(1_048_576);
    let doc_v1 = ConfigDocument::parse(&doc_json("cfg-fleet", 1, 524_288)).unwrap();
    rollout.stage(&doc_v1, &full_adapters).unwrap();
    rollout.commit().unwrap();

    // Adapter payload ceiling below document max_bytes must reject staging cleanly.
    let narrow_adapters = permissive_adapters(262_144);
    let doc_v2 = ConfigDocument::parse(&doc_json("cfg-fleet", 2, 524_288)).unwrap();
    assert!(matches!(
        rollout.stage(&doc_v2, &narrow_adapters),
        Err(RolloutError::Capability(_))
    ));
    assert!(!rollout.has_staged());
    assert_eq!(rollout.active().unwrap().revision(), 1);

    // Re-staging revision 1 does not strictly advance highest_committed.
    assert!(matches!(
        rollout.stage(&doc_v1, &full_adapters),
        Err(RolloutError::RevisionNotAdvanced { .. })
    ));

    // Different config_id is refused.
    let other_cfg = ConfigDocument::parse(&doc_json("cfg-other", 2, 524_288)).unwrap();
    assert!(matches!(
        rollout.stage(&other_cfg, &full_adapters),
        Err(RolloutError::ConfigIdMismatch { .. })
    ));
}

#[test]
fn abort_staged_clears_slot_and_empty_commit_fails() {
    let mut rollout = Rollout::new();
    assert!(matches!(rollout.commit(), Err(RolloutError::NothingStaged)));

    let adapters = permissive_adapters(1_048_576);
    let doc_v1 = ConfigDocument::parse(&doc_json("cfg-abort", 1, 524_288)).unwrap();
    rollout.stage(&doc_v1, &adapters).unwrap();
    let aborted = rollout.abort_staged();
    assert_eq!(aborted.unwrap().revision(), 1);
    assert!(!rollout.has_staged());
    assert!(rollout.active().is_none());
}

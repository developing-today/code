//! Integration contract tests for [`id_config::rollout`].
//!
//! Covers two-phase `Rollout::stage`/`commit`, deterministic `AdapterSet`
//! capability validation failures, monotonic `highest_committed` enforcement
//! across rollbacks, and honest `RollbackOutcome` reporting of reversible vs
//! irreversible external effects and required compensating operations.
//! Refs #10217.

use id_config::{
    AdapterCapabilities, AdapterSet, CONFIG_SCHEMA_VERSION, ConfigDocument, ConfigError,
    ExternalEffect, Rollout, RolloutError, SyncScope, Tier, resolved_digest,
};

fn parse_doc(config_id: &str, rev: u64, max_bytes: u64) -> Result<ConfigDocument, ConfigError> {
    let raw = format!(
        r#"{{
  "schema_version": {CONFIG_SCHEMA_VERSION},
  "config_id": "{config_id}",
  "revision": {rev},
  "mode": "single-node",
  "protocol_versions": ["id/1.0"],
  "ceilings": {{ "max_hops": 4, "max_bytes": {max_bytes}, "max_time_ms": 5000, "max_fan_out": 4 }}
}}"#
    );
    ConfigDocument::parse(&raw)
}

fn full_adapters(max_payload_bytes: u64) -> AdapterSet {
    AdapterSet::new(vec![
        AdapterCapabilities {
            adapter_id: String::from("z-secondary"),
            protocol_versions: vec![String::from("id/1.0")],
            sync_scopes: vec![SyncScope::Metadata, SyncScope::Full],
            tiers: vec![Tier::Cold, Tier::Warm, Tier::Hot],
            max_payload_bytes,
        },
        AdapterCapabilities {
            adapter_id: String::from("a-primary"),
            protocol_versions: vec![String::from("id/1.0")],
            sync_scopes: vec![SyncScope::Metadata, SyncScope::Full],
            tiers: vec![Tier::Cold, Tier::Warm, Tier::Hot],
            max_payload_bytes,
        },
    ])
}

#[test]
fn adapter_set_sorts_deterministically_and_rejects_capability_mismatch_without_activating()
-> Result<(), RolloutError> {
    let sorted = full_adapters(2_097_152);
    let ids: Vec<&str> = sorted
        .adapters()
        .iter()
        .map(|a| a.adapter_id.as_str())
        .collect();
    assert_eq!(ids, vec!["a-primary", "z-secondary"]);

    let mut rollout = Rollout::new();
    let doc1 = parse_doc("cfg-cap", 1, 1_048_576)?;
    let staged1 = rollout.stage(&doc1, &sorted)?;
    assert!(rollout.has_staged());
    assert_eq!(staged1.digest(), resolved_digest(staged1.config())?);
    let active1 = rollout.commit()?;
    assert_eq!(active1.revision(), 1);
    assert!(!rollout.has_staged());
    assert!(!rollout.can_rollback());

    // Payload ceiling exceeds adapter capacity -> stage refuses and active stays at rev 1.
    let tight = full_adapters(512_000);
    let doc2 = parse_doc("cfg-cap", 2, 1_048_576)?;
    let err = rollout.stage(&doc2, &tight);
    assert!(matches!(
        err,
        Err(RolloutError::Capability(ref failure))
            if failure.adapter == "a-primary" && failure.requirement == "payload-ceiling"
    ));
    assert!(!rollout.has_staged());
    assert_eq!(
        rollout.active().map(id_config::RevisionRecord::revision),
        Some(1)
    );
    Ok(())
}

#[test]
fn rollback_reports_external_effects_honestly_and_preserves_high_water_mark()
-> Result<(), RolloutError> {
    let adapters = full_adapters(4_194_304);
    let mut rollout = Rollout::new();

    // No active revision -> effect recording and rollback refuse.
    assert!(matches!(
        rollout.rollback(),
        Err(RolloutError::NoPreviousRevision)
    ));
    assert!(matches!(
        rollout.record_effect(ExternalEffect {
            effect_id: String::from("eff-0"),
            description: String::from("noop"),
            reversible: true,
            compensating_operation: None,
        }),
        Err(RolloutError::NoActiveRevision)
    ));

    let doc1 = parse_doc("cfg-rb", 1, 1_048_576)?;
    rollout.stage(&doc1, &adapters)?;
    let rev1 = rollout.commit()?;

    let doc2 = parse_doc("cfg-rb", 2, 2_097_152)?;
    rollout.stage(&doc2, &adapters)?;
    let rev2 = rollout.commit()?;
    assert!(rollout.can_rollback());
    assert_eq!(rollout.highest_committed(), Some(2));

    // Empty and duplicate effect IDs are rejected.
    assert!(matches!(
        rollout.record_effect(ExternalEffect {
            effect_id: String::from("   "),
            description: String::from("blank"),
            reversible: true,
            compensating_operation: None,
        }),
        Err(RolloutError::EmptyEffectId)
    ));

    rollout.record_effect(ExternalEffect {
        effect_id: String::from("eff-irrev-1"),
        description: String::from("broadcast peer announcement"),
        reversible: false,
        compensating_operation: Some(String::from("emit-superseding-announcement")),
    })?;
    rollout.record_effect(ExternalEffect {
        effect_id: String::from("eff-rev-1"),
        description: String::from("warm cache entry"),
        reversible: true,
        compensating_operation: None,
    })?;
    assert!(matches!(
        rollout.record_effect(ExternalEffect {
            effect_id: String::from("eff-irrev-1"),
            description: String::from("duplicate"),
            reversible: false,
            compensating_operation: None,
        }),
        Err(RolloutError::DuplicateEffect(ref id)) if id == "eff-irrev-1"
    ));
    assert_eq!(rollout.active_effect_count(), 2);

    let outcome = rollout.rollback()?;
    assert_eq!(outcome.restored, rev1);
    assert_eq!(outcome.superseded, rev2);
    assert!(outcome.has_irreversible_effects());
    assert!(outcome.requires_compensation());
    assert_eq!(outcome.irreversible_effects.len(), 1);
    assert_eq!(outcome.reversible_effects.len(), 1);
    assert_eq!(
        outcome.compensations_required,
        vec![String::from("emit-superseding-announcement")]
    );

    // After rollback to rev 1, staging rev 2 again must fail (high-water mark is 2).
    assert!(matches!(
        rollout.stage(&doc2, &adapters),
        Err(RolloutError::RevisionNotAdvanced {
            active: 1,
            highest_committed: 2,
            candidate: 2,
        })
    ));

    // Staging rev 3 succeeds and advances highest_committed upon commit.
    let doc3 = parse_doc("cfg-rb", 3, 1_048_576)?;
    rollout.stage(&doc3, &adapters)?;
    let rev3 = rollout.commit()?;
    assert_eq!(rev3.revision(), 3);
    assert_eq!(rollout.highest_committed(), Some(3));
    Ok(())
}

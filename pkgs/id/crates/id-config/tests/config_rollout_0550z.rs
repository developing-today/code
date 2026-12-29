//! Regression tests for two-phase config rollout capability validation,
//! external effect recording, and rollback high-water-mark enforcement
//! in `id-config` (#10217, #9111).

use std::error::Error;

use id_config::rollout::{
    AdapterCapabilities, AdapterSet, CapabilityValidator, ExternalEffect, Rollout, RolloutError,
    resolved_digest,
};
use id_config::{CONFIG_SCHEMA_VERSION, ConfigDocument, SyncScope, Tier};

fn parse_doc(config_id: &str, rev: u64, max_bytes: u64) -> Result<ConfigDocument, Box<dyn Error>> {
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
    Ok(ConfigDocument::parse(&raw)?)
}

fn base_adapter(id: &str, max_payload_bytes: u64) -> AdapterCapabilities {
    AdapterCapabilities {
        adapter_id: id.to_owned(),
        protocol_versions: vec!["id/1.0".to_owned()],
        sync_scopes: vec![SyncScope::Metadata, SyncScope::Full],
        tiers: vec![Tier::Cold, Tier::Warm, Tier::Hot],
        max_payload_bytes,
    }
}

#[test]
fn adapter_set_sorts_deterministically_and_fails_closed_on_mismatches()
-> Result<(), Box<dyn Error>> {
    let set = AdapterSet::new(vec![
        base_adapter("z-nats", 2_097_152),
        base_adapter("a-iroh", 2_097_152),
    ]);
    let ids: Vec<&str> = set
        .adapters()
        .iter()
        .map(|a| a.adapter_id.as_str())
        .collect();
    assert_eq!(ids, vec!["a-iroh", "z-nats"]);

    let doc = parse_doc("cfg-cap", 1, 1_048_576)?;
    let resolved = doc.resolve()?;
    assert!(set.validate(&resolved).is_ok());

    // Empty adapter_id fails with adapter-identity.
    let empty_id = AdapterSet::new(vec![base_adapter("   ", 2_097_152)]);
    let Err(err) = empty_id.validate(&resolved) else {
        return Err("expected adapter-identity failure".into());
    };
    assert_eq!(err.requirement, "adapter-identity");

    // Payload ceiling smaller than config max_bytes fails with payload-ceiling.
    let small_payload = AdapterSet::new(vec![base_adapter("small-link", 512)]);
    let Err(err) = small_payload.validate(&resolved) else {
        return Err("expected payload-ceiling failure".into());
    };
    assert_eq!(err.requirement, "payload-ceiling");

    // Protocol version mismatch fails with protocol-version.
    let mut wrong_proto_adapter = base_adapter("proto-v2", 2_097_152);
    wrong_proto_adapter.protocol_versions = vec!["id/2.0".to_owned()];
    let wrong_proto = AdapterSet::new(vec![wrong_proto_adapter]);
    let Err(err) = wrong_proto.validate(&resolved) else {
        return Err("expected protocol-version failure".into());
    };
    assert_eq!(err.requirement, "protocol-version");
    Ok(())
}

#[test]
fn rollout_records_effects_partitions_rollback_and_preserves_high_water_mark()
-> Result<(), Box<dyn Error>> {
    let adapters = AdapterSet::new(vec![base_adapter("iroh", 2_097_152)]);
    let mut rollout = Rollout::new();

    // Recording an effect before activation fails with NoActiveRevision.
    let err = rollout.record_effect(ExternalEffect {
        effect_id: "eff-0".to_owned(),
        description: "pre-active".to_owned(),
        reversible: true,
        compensating_operation: None,
    });
    assert!(matches!(err, Err(RolloutError::NoActiveRevision)));

    // Stage and commit rev 1.
    let doc1 = parse_doc("cfg-fleet", 1, 1_048_576)?;
    let staged1 = rollout.stage(&doc1, &adapters)?;
    assert!(rollout.has_staged());
    assert_eq!(staged1.digest(), resolved_digest(staged1.config())?);
    let _active1 = rollout.commit()?;
    assert!(!rollout.has_staged());
    assert!(!rollout.can_rollback());
    assert_eq!(rollout.highest_committed(), Some(1));

    // Stage and commit rev 2.
    let doc2 = parse_doc("cfg-fleet", 2, 1_048_576)?;
    let _staged2 = rollout.stage(&doc2, &adapters)?;
    let _active2 = rollout.commit()?;
    assert!(rollout.can_rollback());
    assert_eq!(rollout.highest_committed(), Some(2));

    // Empty and duplicate effect IDs are rejected.
    assert!(matches!(
        rollout.record_effect(ExternalEffect {
            effect_id: "   ".to_owned(),
            description: "blank".to_owned(),
            reversible: true,
            compensating_operation: None,
        }),
        Err(RolloutError::EmptyEffectId)
    ));

    rollout.record_effect(ExternalEffect {
        effect_id: "eff-irrev".to_owned(),
        description: "published DNS record".to_owned(),
        reversible: false,
        compensating_operation: Some("remove-dns-record".to_owned()),
    })?;
    rollout.record_effect(ExternalEffect {
        effect_id: "eff-rev".to_owned(),
        description: "warmed edge cache".to_owned(),
        reversible: true,
        compensating_operation: None,
    })?;
    assert_eq!(rollout.active_effect_count(), 2);

    assert!(matches!(
        rollout.record_effect(ExternalEffect {
            effect_id: "eff-irrev".to_owned(),
            description: "dup".to_owned(),
            reversible: false,
            compensating_operation: None,
        }),
        Err(RolloutError::DuplicateEffect(_))
    ));

    // Rollback restores rev 1 and honestly reports rev 2's effects.
    let outcome = rollout.rollback()?;
    assert_eq!(outcome.restored.revision(), 1);
    assert_eq!(outcome.superseded.revision(), 2);
    assert!(outcome.has_irreversible_effects());
    assert!(outcome.requires_compensation());
    assert_eq!(outcome.irreversible_effects.len(), 1);
    assert_eq!(
        outcome.compensations_required,
        vec!["remove-dns-record".to_owned()]
    );
    assert_eq!(outcome.reversible_effects.len(), 1);

    // High-water mark stays at 2 after rollback; re-staging rev 2 is rejected.
    assert_eq!(rollout.highest_committed(), Some(2));
    assert!(matches!(
        rollout.stage(&doc2, &adapters),
        Err(RolloutError::RevisionNotAdvanced {
            active: 1,
            highest_committed: 2,
            candidate: 2,
        })
    ));

    // Advancing strictly past high-water mark (rev 3) succeeds.
    let doc3 = parse_doc("cfg-fleet", 3, 1_048_576)?;
    let staged3 = rollout.stage(&doc3, &adapters)?;
    assert_eq!(staged3.revision(), 3);
    Ok(())
}

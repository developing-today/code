//! Integration tests for [`Rollout`] capability-gate fail-closed behavior,
//! external effect tracking, honest rollback compensation reporting, and
//! monotonic post-rollback revision enforcement (#10217).

use id_config::{
    AdapterCapabilities, AdapterSet, CONFIG_SCHEMA_VERSION, ConfigDocument, ExternalEffect,
    Rollout, RolloutError, SyncScope, Tier, resolved_digest,
};

fn parse_doc(config_id: &str, rev: u64, max_bytes: u64) -> Result<ConfigDocument, String> {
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
    ConfigDocument::parse(&raw).map_err(|err| err.to_string())
}

fn adapters_with_ceiling(max_payload_bytes: u64, protocol: &str) -> AdapterSet {
    AdapterSet::new(vec![AdapterCapabilities {
        adapter_id: "nats-edge".to_owned(),
        protocol_versions: vec![protocol.to_owned()],
        sync_scopes: vec![SyncScope::Metadata, SyncScope::Full],
        tiers: vec![Tier::Cold, Tier::Warm, Tier::Hot],
        max_payload_bytes,
    }])
}

#[test]
fn capability_mismatch_rejects_stage_and_preserves_active_revision() -> Result<(), String> {
    let good_adapters = adapters_with_ceiling(2_097_152, "id/1.0");
    let mut rollout = Rollout::new();

    let doc1 = parse_doc("fleet-prod", 1, 1_048_576)?;
    let staged1 = rollout
        .stage(&doc1, &good_adapters)
        .map_err(|err| err.to_string())?;
    assert!(rollout.has_staged());
    assert_eq!(
        staged1.digest(),
        resolved_digest(staged1.config()).map_err(|err| err.to_string())?
    );
    rollout.commit().map_err(|err| err.to_string())?;
    assert!(!rollout.has_staged());
    assert!(!rollout.can_rollback());
    assert_eq!(rollout.highest_committed(), Some(1));

    // Reject payload ceiling violation without disturbing active revision 1.
    let doc2_oversize = parse_doc("fleet-prod", 2, 4_194_304)?;
    let ceiling_err = rollout.stage(&doc2_oversize, &good_adapters);
    assert!(matches!(
        ceiling_err,
        Err(RolloutError::Capability(ref failure)) if failure.requirement == "payload-ceiling"
    ));
    assert!(!rollout.has_staged());
    assert_eq!(rollout.active().map(|rec| rec.revision()), Some(1));

    // Reject protocol version mismatch without disturbing active revision 1.
    let bad_proto_adapters = adapters_with_ceiling(2_097_152, "id/2.0");
    let doc2 = parse_doc("fleet-prod", 2, 1_048_576)?;
    let proto_err = rollout.stage(&doc2, &bad_proto_adapters);
    assert!(matches!(
        proto_err,
        Err(RolloutError::Capability(ref failure)) if failure.requirement == "protocol-version"
    ));
    assert_eq!(rollout.active().map(|rec| rec.revision()), Some(1));
    Ok(())
}

#[test]
fn rollback_reports_irreversible_effects_and_enforces_monotonic_high_water() -> Result<(), String> {
    let adapters = adapters_with_ceiling(2_097_152, "id/1.0");
    let mut rollout = Rollout::new();

    // Recording an effect before any active revision fails cleanly.
    let no_active = rollout.record_effect(ExternalEffect {
        effect_id: "eff-0".to_owned(),
        description: "pre-activation".to_owned(),
        reversible: true,
        compensating_operation: None,
    });
    assert!(matches!(no_active, Err(RolloutError::NoActiveRevision)));

    // Activate revision 1 and revision 2.
    let doc1 = parse_doc("fleet-prod", 1, 1_048_576)?;
    rollout
        .stage(&doc1, &adapters)
        .map_err(|err| err.to_string())?;
    let active1 = rollout.commit().map_err(|err| err.to_string())?;

    let doc2 = parse_doc("fleet-prod", 2, 1_048_576)?;
    rollout
        .stage(&doc2, &adapters)
        .map_err(|err| err.to_string())?;
    let active2 = rollout.commit().map_err(|err| err.to_string())?;
    assert!(rollout.can_rollback());
    assert_eq!(rollout.highest_committed(), Some(2));

    // Empty and duplicate effect ids are rejected.
    let empty_err = rollout.record_effect(ExternalEffect {
        effect_id: "   ".to_owned(),
        description: "blank".to_owned(),
        reversible: true,
        compensating_operation: None,
    });
    assert!(matches!(empty_err, Err(RolloutError::EmptyEffectId)));

    rollout
        .record_effect(ExternalEffect {
            effect_id: "dns-cutover".to_owned(),
            description: "Published edge DNS weight shift".to_owned(),
            reversible: false,
            compensating_operation: Some("revert-dns-weights".to_owned()),
        })
        .map_err(|err| err.to_string())?;
    rollout
        .record_effect(ExternalEffect {
            effect_id: "cache-warm".to_owned(),
            description: "Warmed regional read cache".to_owned(),
            reversible: true,
            compensating_operation: None,
        })
        .map_err(|err| err.to_string())?;
    assert_eq!(rollout.active_effect_count(), 2);

    let dup_err = rollout.record_effect(ExternalEffect {
        effect_id: "dns-cutover".to_owned(),
        description: "duplicate".to_owned(),
        reversible: false,
        compensating_operation: None,
    });
    assert!(matches!(dup_err, Err(RolloutError::DuplicateEffect(_))));

    // Rollback restores revision 1 and honestly names revision 2's effects.
    let outcome = rollout.rollback().map_err(|err| err.to_string())?;
    assert_eq!(outcome.restored.revision(), active1.revision());
    assert_eq!(outcome.restored.digest(), active1.digest());
    assert_eq!(outcome.superseded.revision(), active2.revision());
    assert!(outcome.has_irreversible_effects());
    assert!(outcome.requires_compensation());
    assert_eq!(outcome.irreversible_effects.len(), 1);
    assert_eq!(outcome.reversible_effects.len(), 1);
    assert_eq!(
        outcome.compensations_required,
        vec!["revert-dns-weights".to_owned()]
    );

    // Even after rollback to rev 1, staging rev 2 again is rejected (high-water is 2).
    let replay_rev2 = rollout.stage(&doc2, &adapters);
    assert!(matches!(
        replay_rev2,
        Err(RolloutError::RevisionNotAdvanced {
            active: 1,
            highest_committed: 2,
            candidate: 2,
        })
    ));

    // Revision 3 strictly advances the high-water mark and stages cleanly.
    let doc3 = parse_doc("fleet-prod", 3, 1_048_576)?;
    let staged3 = rollout
        .stage(&doc3, &adapters)
        .map_err(|err| err.to_string())?;
    assert_eq!(staged3.revision(), 3);
    Ok(())
}

//! Contract tests for `id-config` staged rollout activation, high-water mark,
//! adapter capability gates, and honest rollback effect accounting.

use id_config::{
    AdapterCapabilities, AdapterSet, CapabilityFailure, ConfigDocument, ExternalEffect, Rollout,
    RolloutError, SyncScope, Tier, resolved_digest,
};

fn valid_doc(config_id: &str, revision: u64, max_bytes: u64) -> Result<ConfigDocument, String> {
    let raw = format!(
        r#"{{
            "schema_version": 1,
            "config_id": "{config_id}",
            "revision": {revision},
            "mode": "single-node",
            "protocol_versions": ["id/2"],
            "ceilings": {{"max_hops": 4, "max_bytes": {max_bytes}, "max_time_ms": 5000, "max_fan_out": 4}}
        }}"#
    );
    ConfigDocument::parse(&raw).map_err(|err| err.to_string())
}

fn adapter(id: &str, max_payload_bytes: u64) -> AdapterCapabilities {
    AdapterCapabilities {
        adapter_id: id.to_owned(),
        protocol_versions: vec!["id/2".to_owned()],
        sync_scopes: vec![SyncScope::Metadata, SyncScope::Full],
        tiers: vec![Tier::Cold, Tier::Warm, Tier::Hot],
        max_payload_bytes,
    }
}

#[test]
fn adapter_set_sorts_deterministically_and_fails_closed_in_id_order() {
    let set = AdapterSet::new(vec![
        adapter("z-relay", 512),
        adapter("a-edge", 512),
        adapter("m-core", 4096),
    ]);
    let ids: Vec<&str> = set
        .adapters()
        .iter()
        .map(|a| a.adapter_id.as_str())
        .collect();
    assert_eq!(ids, vec!["a-edge", "m-core", "z-relay"]);

    let doc = valid_doc("fleet-cfg", 1, 1024);
    assert!(doc.is_ok());
    if let Ok(doc) = doc {
        let mut rollout = Rollout::new();
        let err = rollout.stage(&doc, &set);
        assert!(matches!(
            err,
            Err(RolloutError::Capability(CapabilityFailure {
                ref adapter,
                requirement: "payload-ceiling",
                ..
            })) if adapter == "a-edge"
        ));
        assert!(!rollout.has_staged());
        assert!(rollout.active().is_none());
    }
}

#[test]
fn adapter_validation_rejects_empty_id_and_protocol_mismatch() {
    let doc = valid_doc("fleet-cfg", 1, 1024);
    assert!(doc.is_ok());
    if let Ok(doc) = doc {
        let empty_id_set = AdapterSet::new(vec![adapter("   ", 4096)]);
        let mut rollout = Rollout::new();
        assert!(matches!(
            rollout.stage(&doc, &empty_id_set),
            Err(RolloutError::Capability(CapabilityFailure {
                requirement: "adapter-identity",
                ..
            }))
        ));

        let mut bad_proto = adapter("iroh", 4096);
        bad_proto.protocol_versions = vec!["id/99".to_owned()];
        let proto_set = AdapterSet::new(vec![bad_proto]);
        assert!(matches!(
            rollout.stage(&doc, &proto_set),
            Err(RolloutError::Capability(CapabilityFailure {
                requirement: "protocol-version",
                ..
            }))
        ));
    }
}

#[test]
fn high_water_mark_blocks_revision_reuse_even_after_rollback() {
    let set = AdapterSet::new(vec![adapter("iroh", 8192)]);
    let mut rollout = Rollout::new();

    let d1 = valid_doc("prod-cfg", 1, 1024);
    let d2 = valid_doc("prod-cfg", 2, 2048);
    let d3 = valid_doc("prod-cfg", 3, 2048);
    let wrong_id = valid_doc("other-cfg", 4, 1024);
    assert!(d1.is_ok() && d2.is_ok() && d3.is_ok() && wrong_id.is_ok());

    if let (Ok(d1), Ok(d2), Ok(d3), Ok(wrong_id)) = (d1, d2, d3, wrong_id) {
        let s1 = rollout.stage(&d1, &set);
        assert!(s1.is_ok());
        assert!(rollout.has_staged());
        assert!(rollout.commit().is_ok());
        assert!(!rollout.can_rollback());
        assert_eq!(rollout.highest_committed(), Some(1));

        // Wrong config_id is rejected without mutating state.
        assert!(matches!(
            rollout.stage(&wrong_id, &set),
            Err(RolloutError::ConfigIdMismatch { .. })
        ));

        // Advance to revision 2.
        assert!(rollout.stage(&d2, &set).is_ok());
        let r2 = rollout.commit();
        assert!(r2.is_ok());
        assert!(rollout.can_rollback());
        assert_eq!(rollout.highest_committed(), Some(2));

        // Rollback restores revision 1, but highest_committed stays at 2.
        let outcome = rollout.rollback();
        assert!(outcome.is_ok());
        if let Ok(outcome) = outcome {
            assert_eq!(outcome.restored.revision(), 1);
            assert_eq!(outcome.superseded.revision(), 2);
            assert!(!outcome.has_irreversible_effects());
            assert!(!outcome.requires_compensation());
        }
        assert_eq!(rollout.highest_committed(), Some(2));

        // Staging revision 2 again must be refused because high-water mark is 2.
        assert!(matches!(
            rollout.stage(&d2, &set),
            Err(RolloutError::RevisionNotAdvanced {
                active: 1,
                highest_committed: 2,
                candidate: 2,
            })
        ));

        // Staging revision 3 succeeds and digest matches resolved_digest.
        let s3 = rollout.stage(&d3, &set);
        assert!(s3.is_ok());
        if let Ok(s3) = s3 {
            let expected_digest = resolved_digest(s3.config());
            assert!(expected_digest.is_ok());
            if let Ok(expected) = expected_digest {
                assert_eq!(s3.digest(), expected);
            }
        }
    }
}

#[test]
fn external_effects_partition_honestly_on_rollback_and_reject_bad_ids() {
    let set = AdapterSet::new(vec![adapter("iroh", 8192)]);
    let mut rollout = Rollout::new();

    // Recording before any active revision fails.
    assert!(matches!(
        rollout.record_effect(ExternalEffect {
            effect_id: "eff-0".to_owned(),
            description: "no active rev".to_owned(),
            reversible: true,
            compensating_operation: None,
        }),
        Err(RolloutError::NoActiveRevision)
    ));

    let d1 = valid_doc("cloud-cfg", 1, 1024);
    let d2 = valid_doc("cloud-cfg", 2, 1024);
    assert!(d1.is_ok() && d2.is_ok());

    if let (Ok(d1), Ok(d2)) = (d1, d2) {
        assert!(rollout.stage(&d1, &set).is_ok());
        assert!(rollout.commit().is_ok());
        assert!(rollout.stage(&d2, &set).is_ok());
        assert!(rollout.commit().is_ok());

        // Empty effect_id rejected.
        assert!(matches!(
            rollout.record_effect(ExternalEffect {
                effect_id: "   ".to_owned(),
                description: "blank".to_owned(),
                reversible: false,
                compensating_operation: None,
            }),
            Err(RolloutError::EmptyEffectId)
        ));

        assert!(
            rollout
                .record_effect(ExternalEffect {
                    effect_id: "dns-cutover".to_owned(),
                    description: "Published DNS record".to_owned(),
                    reversible: false,
                    compensating_operation: Some("restore-dns-zone".to_owned()),
                })
                .is_ok()
        );
        // Duplicate effect_id under same active revision rejected.
        assert!(matches!(
            rollout.record_effect(ExternalEffect {
                effect_id: "dns-cutover".to_owned(),
                description: "duplicate".to_owned(),
                reversible: false,
                compensating_operation: None,
            }),
            Err(RolloutError::DuplicateEffect(ref id)) if id == "dns-cutover"
        ));

        assert!(
            rollout
                .record_effect(ExternalEffect {
                    effect_id: "cache-warm".to_owned(),
                    description: "Populated edge cache".to_owned(),
                    reversible: true,
                    compensating_operation: None,
                })
                .is_ok()
        );
        assert_eq!(rollout.active_effect_count(), 2);

        let outcome = rollout.rollback();
        assert!(outcome.is_ok());
        if let Ok(outcome) = outcome {
            assert!(outcome.has_irreversible_effects());
            assert!(outcome.requires_compensation());
            assert_eq!(outcome.irreversible_effects.len(), 1);
            assert_eq!(outcome.reversible_effects.len(), 1);
            assert_eq!(
                outcome.compensations_required,
                vec!["restore-dns-zone".to_owned()]
            );
        }
        // Restored revision 1 has 0 recorded effects.
        assert_eq!(rollout.active_effect_count(), 0);
    }
}

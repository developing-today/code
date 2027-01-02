//! Contract tests for `id_config::rollout` (slice 9111-05, #10217).

use id_config::{
    AdapterCapabilities, AdapterSet, ConfigDocument, ExternalEffect, Rollout, RolloutError,
    SyncScope, Tier, resolved_digest,
};

fn doc(config_id: &str, revision: u64, mode: &str, max_bytes: u64) -> Result<ConfigDocument, RolloutError> {
    let json = format!(
        r#"{{
            "schema_version": 1,
            "config_id": "{config_id}",
            "revision": {revision},
            "mode": "{mode}",
            "protocol_versions": ["id/2"],
            "ceilings": {{
                "max_hops": 5,
                "max_bytes": {max_bytes},
                "max_time_ms": 5000,
                "max_fan_out": 8
            }}
        }}"#
    );
    Ok(ConfigDocument::parse(&json)?)
}

fn full_adapters() -> AdapterSet {
    AdapterSet::new(vec![
        AdapterCapabilities {
            adapter_id: "z-sync".to_owned(),
            protocol_versions: vec!["id/2".to_owned()],
            sync_scopes: vec![SyncScope::Metadata, SyncScope::Full],
            tiers: vec![Tier::Cold, Tier::Warm, Tier::Hot],
            max_payload_bytes: 1_048_576,
        },
        AdapterCapabilities {
            adapter_id: "a-store".to_owned(),
            protocol_versions: vec!["id/2".to_owned()],
            sync_scopes: vec![SyncScope::Metadata, SyncScope::Full],
            tiers: vec![Tier::Cold, Tier::Warm, Tier::Hot],
            max_payload_bytes: 1_048_576,
        },
    ])
}

#[test]
fn two_phase_stage_commit_abort_and_high_water_mark_after_rollback() -> Result<(), RolloutError> {
    let adapters = full_adapters();
    // AdapterSet sorts deterministically by adapter_id.
    assert_eq!(adapters.adapters()[0].adapter_id, "a-store");
    assert_eq!(adapters.adapters()[1].adapter_id, "z-sync");

    let mut rollout = Rollout::new();
    assert!(!rollout.has_staged());
    assert!(!rollout.can_rollback());
    assert_eq!(rollout.highest_committed(), None);
    assert!(matches!(rollout.commit(), Err(RolloutError::NothingStaged)));
    assert!(matches!(
        rollout.rollback(),
        Err(RolloutError::NoActiveRevision)
    ));

    let rev1 = doc("cfg-main", 1, "single-node", 65_536)?;
    let staged1 = rollout.stage(&rev1, &adapters)?;
    assert!(rollout.has_staged());
    assert_eq!(staged1.revision(), 1);
    assert_eq!(staged1.digest(), resolved_digest(staged1.config())?);

    // Single-slot staging rejects a second stage until commit or abort.
    let rev2 = doc("cfg-main", 2, "hosted-tenant", 65_536)?;
    assert!(matches!(
        rollout.stage(&rev2, &adapters),
        Err(RolloutError::AlreadyStaged { revision: 1 })
    ));

    // Abort clears the staged slot cleanly.
    let aborted = rollout.abort_staged();
    assert_eq!(aborted.as_ref().map(id_config::RevisionRecord::revision), Some(1));
    assert!(!rollout.has_staged());

    // Stage and commit rev1, then rev2.
    rollout.stage(&rev1, &adapters)?;
    let active1 = rollout.commit()?;
    assert_eq!(active1.revision(), 1);
    assert!(!rollout.can_rollback());

    // Wrong config_id is rejected without touching active state.
    let other_cfg = doc("cfg-other", 2, "hosted-tenant", 65_536)?;
    assert!(matches!(
        rollout.stage(&other_cfg, &adapters),
        Err(RolloutError::ConfigIdMismatch { .. })
    ));

    rollout.stage(&rev2, &adapters)?;
    let active2 = rollout.commit()?;
    assert_eq!(active2.revision(), 2);
    assert_eq!(rollout.highest_committed(), Some(2));
    assert!(rollout.can_rollback());

    // Roll back to rev1, then verify rev2 cannot be re-staged (high-water mark stays 2).
    let outcome = rollout.rollback()?;
    assert_eq!(outcome.restored.revision(), 1);
    assert_eq!(outcome.restored.digest(), active1.digest());
    assert_eq!(outcome.superseded.revision(), 2);
    assert!(!outcome.has_irreversible_effects());
    assert!(!outcome.requires_compensation());

    assert!(matches!(
        rollout.stage(&rev2, &adapters),
        Err(RolloutError::RevisionNotAdvanced {
            active: 1,
            highest_committed: 2,
            candidate: 2,
        })
    ));

    // Revision 3 strictly exceeds highest_committed (2) and stages cleanly.
    let rev3 = doc("cfg-main", 3, "federated-relay", 65_536)?;
    let staged3 = rollout.stage(&rev3, &adapters)?;
    assert_eq!(staged3.revision(), 3);
    Ok(())
}

#[test]
fn adapter_capability_failures_leave_active_revision_untouched() -> Result<(), RolloutError> {
    let adapters = full_adapters();
    let mut rollout = Rollout::new();
    let rev1 = doc("cfg-cap", 1, "single-node", 4_096)?;
    rollout.stage(&rev1, &adapters)?;
    rollout.commit()?;

    let rev2 = doc("cfg-cap", 2, "hosted-tenant", 65_536)?;
    let failure_cases = [
        (
            "adapter-identity",
            AdapterCapabilities {
                adapter_id: "  ".to_owned(),
                protocol_versions: vec!["id/2".to_owned()],
                sync_scopes: vec![SyncScope::Full],
                tiers: vec![Tier::Warm],
                max_payload_bytes: 131_072,
            },
        ),
        (
            "protocol-version",
            AdapterCapabilities {
                adapter_id: "proto-old".to_owned(),
                protocol_versions: vec!["id/1".to_owned()],
                sync_scopes: vec![SyncScope::Full],
                tiers: vec![Tier::Warm],
                max_payload_bytes: 131_072,
            },
        ),
        (
            "sync-scope",
            AdapterCapabilities {
                adapter_id: "meta-only".to_owned(),
                protocol_versions: vec!["id/2".to_owned()],
                sync_scopes: vec![SyncScope::Metadata],
                tiers: vec![Tier::Warm],
                max_payload_bytes: 131_072,
            },
        ),
        (
            "tier",
            AdapterCapabilities {
                adapter_id: "cold-only".to_owned(),
                protocol_versions: vec!["id/2".to_owned()],
                sync_scopes: vec![SyncScope::Full],
                tiers: vec![Tier::Cold],
                max_payload_bytes: 131_072,
            },
        ),
        (
            "payload-ceiling",
            AdapterCapabilities {
                adapter_id: "small-buf".to_owned(),
                protocol_versions: vec!["id/2".to_owned()],
                sync_scopes: vec![SyncScope::Full],
                tiers: vec![Tier::Warm],
                max_payload_bytes: 32_768,
            },
        ),
    ];

    for (expected_req, cap) in failure_cases {
        let set = AdapterSet::new(vec![cap]);
        match rollout.stage(&rev2, &set) {
            Err(RolloutError::Capability(fail)) => assert_eq!(fail.requirement, expected_req),
            other => {
                assert_eq!(
                    format!("{other:?}"),
                    format!("Err(Capability({expected_req}))")
                );
            }
        }
        assert!(!rollout.has_staged());
        assert_eq!(rollout.active().map(id_config::RevisionRecord::revision), Some(1));
    }
    Ok(())
}

#[test]
fn rollback_partitions_external_effects_and_preserves_compensation_order()
-> Result<(), RolloutError> {
    let adapters = full_adapters();
    let mut rollout = Rollout::new();
    assert!(matches!(
        rollout.record_effect(ExternalEffect {
            effect_id: "e0".to_owned(),
            description: "no active rev".to_owned(),
            reversible: true,
            compensating_operation: None,
        }),
        Err(RolloutError::NoActiveRevision)
    ));

    let rev1 = doc("cfg-fx", 1, "single-node", 4_096)?;
    rollout.stage(&rev1, &adapters)?;
    rollout.commit()?;

    let rev2 = doc("cfg-fx", 2, "hosted-tenant", 4_096)?;
    rollout.stage(&rev2, &adapters)?;
    rollout.commit()?;

    assert!(matches!(
        rollout.record_effect(ExternalEffect {
            effect_id: "  ".to_owned(),
            description: "blank id".to_owned(),
            reversible: false,
            compensating_operation: None,
        }),
        Err(RolloutError::EmptyEffectId)
    ));

    rollout.record_effect(ExternalEffect {
        effect_id: "fx-1".to_owned(),
        description: "published federation invite".to_owned(),
        reversible: false,
        compensating_operation: Some("revoke-invite:inv-1".to_owned()),
    })?;
    rollout.record_effect(ExternalEffect {
        effect_id: "fx-2".to_owned(),
        description: "warmed local cache".to_owned(),
        reversible: true,
        compensating_operation: None,
    })?;
    rollout.record_effect(ExternalEffect {
        effect_id: "fx-3".to_owned(),
        description: "emitted webhook".to_owned(),
        reversible: false,
        compensating_operation: Some("emit-cancel-webhook:wh-3".to_owned()),
    })?;
    assert_eq!(rollout.active_effect_count(), 3);

    // Duplicate effect id on the same active revision is rejected.
    assert!(matches!(
        rollout.record_effect(ExternalEffect {
            effect_id: "fx-1".to_owned(),
            description: "dup".to_owned(),
            reversible: false,
            compensating_operation: None,
        }),
        Err(RolloutError::DuplicateEffect(_))
    ));

    let outcome = rollout.rollback()?;
    assert!(outcome.has_irreversible_effects());
    assert!(outcome.requires_compensation());
    assert_eq!(outcome.irreversible_effects.len(), 2);
    assert_eq!(outcome.reversible_effects.len(), 1);
    assert_eq!(
        outcome.compensations_required,
        vec![
            "revoke-invite:inv-1".to_owned(),
            "emit-cancel-webhook:wh-3".to_owned(),
        ]
    );
    Ok(())
}

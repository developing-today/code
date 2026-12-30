#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_config::{
    AdapterCapabilities, AdapterSet, ConfigDocument, ExternalEffect, Rollout, RolloutError,
    SyncScope, Tier,
};

fn doc(revision: u64) -> ConfigDocument {
    ConfigDocument::parse(&format!(
        r#"{{
            "schema_version": 1,
            "config_id": "cfg-eff",
            "revision": {revision},
            "mode": "single-node",
            "protocol_versions": ["id/2"],
            "ceilings": {{"max_hops": 4, "max_bytes": 1024, "max_time_ms": 5000, "max_fan_out": 4}}
        }}"#
    ))
    .unwrap()
}

fn set() -> AdapterSet {
    AdapterSet::new(vec![AdapterCapabilities {
        adapter_id: "iroh".to_owned(),
        protocol_versions: vec!["id/2".to_owned()],
        sync_scopes: vec![SyncScope::Metadata],
        tiers: vec![Tier::Cold],
        max_payload_bytes: 4096,
    }])
}

#[test]
fn record_effect_guards_and_rollback_effect_partitioning() {
    let mut rollout = Rollout::new();
    let sample = ExternalEffect {
        effect_id: "eff-1".to_owned(),
        description: "published webhook".to_owned(),
        reversible: false,
        compensating_operation: Some("send retraction".to_owned()),
    };
    assert!(matches!(
        rollout.record_effect(sample.clone()),
        Err(RolloutError::NoActiveRevision)
    ));
    assert!(matches!(
        rollout.rollback(),
        Err(RolloutError::NoPreviousRevision)
    ));

    let adapters = set();
    rollout.stage(&doc(1), &adapters).unwrap();
    rollout.commit().unwrap();
    assert!(matches!(
        rollout.rollback(),
        Err(RolloutError::NoPreviousRevision)
    ));

    // Empty effect id rejected.
    assert!(matches!(
        rollout.record_effect(ExternalEffect {
            effect_id: "  ".to_owned(),
            description: "blank".to_owned(),
            reversible: true,
            compensating_operation: None,
        }),
        Err(RolloutError::EmptyEffectId)
    ));

    // Effect recorded on rev 1 must not appear when rolling back rev 2 -> rev 1.
    rollout
        .record_effect(ExternalEffect {
            effect_id: "rev1-eff".to_owned(),
            description: "rev1 only".to_owned(),
            reversible: false,
            compensating_operation: Some("rev1-comp".to_owned()),
        })
        .unwrap();

    rollout.stage(&doc(2), &adapters).unwrap();
    rollout.commit().unwrap();
    rollout.record_effect(sample.clone()).unwrap();
    assert!(matches!(
        rollout.record_effect(sample),
        Err(RolloutError::DuplicateEffect(ref id)) if id == "eff-1"
    ));
    rollout
        .record_effect(ExternalEffect {
            effect_id: "eff-2".to_owned(),
            description: "irrev without comp".to_owned(),
            reversible: false,
            compensating_operation: None,
        })
        .unwrap();
    rollout
        .record_effect(ExternalEffect {
            effect_id: "eff-3".to_owned(),
            description: "cache warm".to_owned(),
            reversible: true,
            compensating_operation: None,
        })
        .unwrap();

    let outcome = rollout.rollback().unwrap();
    assert_eq!(outcome.restored.revision(), 1);
    assert_eq!(outcome.superseded.revision(), 2);
    assert_eq!(outcome.irreversible_effects.len(), 2);
    assert_eq!(outcome.compensations_required, vec!["send retraction"]);
    assert_eq!(outcome.reversible_effects.len(), 1);
    assert_eq!(outcome.reversible_effects[0].effect_id, "eff-3");

    // Symmetric rollback restores rev 2 and reports rev 1's effect.
    let outcome2 = rollout.rollback().unwrap();
    assert_eq!(outcome2.restored.revision(), 2);
    assert_eq!(outcome2.superseded.revision(), 1);
    assert_eq!(outcome2.compensations_required, vec!["rev1-comp"]);
}

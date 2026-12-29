//! Integration tests for `id_config::rollout` staged activation, capability gates, and rollback.
//!
//! Refs #9111, #10217.

use id_config::{
    AdapterCapabilities, AdapterSet, ConfigDocument, ExternalEffect, Rollout, RolloutError,
    SyncScope, Tier, resolved_digest,
};

fn doc_json(config_id: &str, revision: u64, max_bytes: u64) -> String {
    format!(
        r#"{{
            "schema_version": 1,
            "config_id": "{config_id}",
            "revision": {revision},
            "mode": "hosted-tenant",
            "protocol_versions": ["id/2", "id/1"],
            "ceilings": {{
                "max_hops": 4,
                "max_bytes": {max_bytes},
                "max_time_ms": 5000,
                "max_fan_out": 4
            }}
        }}"#
    )
}

fn compatible_adapters() -> AdapterSet {
    AdapterSet::new(vec![AdapterCapabilities {
        adapter_id: "store-primary".to_owned(),
        protocol_versions: vec!["id/2".to_owned()],
        sync_scopes: vec![SyncScope::Metadata, SyncScope::Full],
        tiers: vec![Tier::Cold, Tier::Warm, Tier::Hot],
        max_payload_bytes: 4096,
    }])
}

#[test]
fn resolved_digest_is_deterministic_across_allowlist_and_override_order() {
    let raw_a = r#"{
        "schema_version": 1,
        "config_id": "cluster-main",
        "revision": 1,
        "mode": "hosted-tenant",
        "protocol_versions": ["id/2", "id/1"],
        "ceilings": {"max_hops": 4, "max_bytes": 2048, "max_time_ms": 5000, "max_fan_out": 4},
        "overrides": [
            {"scope": "tenant-b", "ceilings": {"max_hops": 3}},
            {"scope": "tenant-a", "ceilings": {"max_bytes": 1024}}
        ]
    }"#;
    let raw_b = r#"{
        "schema_version": 1,
        "config_id": "cluster-main",
        "revision": 1,
        "mode": "hosted-tenant",
        "protocol_versions": ["id/1", "id/2"],
        "ceilings": {"max_hops": 4, "max_bytes": 2048, "max_time_ms": 5000, "max_fan_out": 4},
        "overrides": [
            {"scope": "tenant-a", "ceilings": {"max_bytes": 1024}},
            {"scope": "tenant-b", "ceilings": {"max_hops": 3}}
        ]
    }"#;

    let doc_a = ConfigDocument::parse(raw_a);
    let doc_b = ConfigDocument::parse(raw_b);
    assert!(doc_a.is_ok());
    assert!(doc_b.is_ok());
    let (Ok(da), Ok(db)) = (doc_a, doc_b) else {
        return;
    };

    let res_a = da.resolve();
    let res_b = db.resolve();
    assert!(res_a.is_ok());
    assert!(res_b.is_ok());
    let (Ok(ra), Ok(rb)) = (res_a, res_b) else {
        return;
    };

    let dig_a = resolved_digest(&ra);
    let dig_b = resolved_digest(&rb);
    assert!(dig_a.is_ok());
    assert!(dig_b.is_ok());
    if let (Ok(ha), Ok(hb)) = (dig_a, dig_b) {
        assert_eq!(ha.len(), 64);
        assert!(
            ha.chars()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        );
        assert_eq!(ha, hb);
    }
}

#[test]
fn adapter_capability_rejections_leave_active_revision_unchanged() {
    let mut rollout = Rollout::new();
    let ok_adapters = compatible_adapters();

    let rev1 = ConfigDocument::parse(&doc_json("cfg-prod", 1, 1024));
    assert!(rev1.is_ok());
    let Ok(doc1) = rev1 else {
        return;
    };
    assert!(rollout.stage(&doc1, &ok_adapters).is_ok());
    assert!(rollout.commit().is_ok());

    let rev2 = ConfigDocument::parse(&doc_json("cfg-prod", 2, 2048));
    assert!(rev2.is_ok());
    let Ok(doc2) = rev2 else {
        return;
    };

    let cases: [(&str, AdapterCapabilities); 5] = [
        (
            "adapter-identity",
            AdapterCapabilities {
                adapter_id: "   ".to_owned(),
                protocol_versions: vec!["id/2".to_owned()],
                sync_scopes: vec![SyncScope::Full],
                tiers: vec![Tier::Warm],
                max_payload_bytes: 4096,
            },
        ),
        (
            "protocol-version",
            AdapterCapabilities {
                adapter_id: "proto-mismatch".to_owned(),
                protocol_versions: vec!["id/9".to_owned()],
                sync_scopes: vec![SyncScope::Full],
                tiers: vec![Tier::Warm],
                max_payload_bytes: 4096,
            },
        ),
        (
            "sync-scope",
            AdapterCapabilities {
                adapter_id: "scope-mismatch".to_owned(),
                protocol_versions: vec!["id/2".to_owned()],
                sync_scopes: vec![SyncScope::Metadata],
                tiers: vec![Tier::Warm],
                max_payload_bytes: 4096,
            },
        ),
        (
            "tier",
            AdapterCapabilities {
                adapter_id: "tier-mismatch".to_owned(),
                protocol_versions: vec!["id/2".to_owned()],
                sync_scopes: vec![SyncScope::Full],
                tiers: vec![Tier::Cold],
                max_payload_bytes: 4096,
            },
        ),
        (
            "payload-ceiling",
            AdapterCapabilities {
                adapter_id: "small-payload".to_owned(),
                protocol_versions: vec!["id/2".to_owned()],
                sync_scopes: vec![SyncScope::Full],
                tiers: vec![Tier::Warm],
                max_payload_bytes: 1024,
            },
        ),
    ];

    for (expected_req, cap) in cases {
        let bad_set = AdapterSet::new(vec![cap]);
        let res = rollout.stage(&doc2, &bad_set);
        assert!(matches!(
            res,
            Err(RolloutError::Capability(ref failure)) if failure.requirement == expected_req
        ));
        assert!(!rollout.has_staged());
        assert_eq!(rollout.active().map(|r| r.revision()), Some(1));
    }
}

#[test]
fn rollout_commit_rollback_effects_and_monotonic_revision_high_water_mark() {
    let mut rollout = Rollout::new();
    let adapters = compatible_adapters();

    assert!(matches!(rollout.commit(), Err(RolloutError::NothingStaged)));
    assert!(matches!(
        rollout.rollback(),
        Err(RolloutError::NoPreviousRevision)
    ));
    assert_eq!(rollout.active_effect_count(), 0);

    let Ok(doc1) = ConfigDocument::parse(&doc_json("cfg-core", 1, 1024)) else {
        return;
    };
    let Ok(doc2) = ConfigDocument::parse(&doc_json("cfg-core", 2, 2048)) else {
        return;
    };
    let Ok(doc3) = ConfigDocument::parse(&doc_json("cfg-core", 3, 2048)) else {
        return;
    };
    let Ok(other_cfg) = ConfigDocument::parse(&doc_json("cfg-other", 3, 2048)) else {
        return;
    };

    assert!(rollout.stage(&doc1, &adapters).is_ok());
    assert!(rollout.has_staged());
    assert!(rollout.commit().is_ok());
    assert!(!rollout.can_rollback());
    assert_eq!(rollout.highest_committed(), Some(1));

    // Single-slot staging and abort
    assert!(rollout.stage(&doc2, &adapters).is_ok());
    assert!(matches!(
        rollout.stage(&doc3, &adapters),
        Err(RolloutError::AlreadyStaged { revision: 2 })
    ));
    let aborted = rollout.abort_staged();
    assert_eq!(aborted.map(|r| r.revision()), Some(2));
    assert!(!rollout.has_staged());

    // Commit rev 2 and record external effects
    assert!(rollout.stage(&doc2, &adapters).is_ok());
    assert!(rollout.commit().is_ok());
    assert!(rollout.can_rollback());
    assert_eq!(rollout.highest_committed(), Some(2));

    assert!(matches!(
        rollout.record_effect(ExternalEffect {
            effect_id: "  ".to_owned(),
            description: "empty".to_owned(),
            reversible: true,
            compensating_operation: None,
        }),
        Err(RolloutError::EmptyEffectId)
    ));

    let irrev = ExternalEffect {
        effect_id: "eff-irrev-1".to_owned(),
        description: "published federation lease".to_owned(),
        reversible: false,
        compensating_operation: Some("revoke-federation-lease".to_owned()),
    };
    assert!(rollout.record_effect(irrev.clone()).is_ok());
    assert!(matches!(
        rollout.record_effect(irrev),
        Err(RolloutError::DuplicateEffect(ref id)) if id == "eff-irrev-1"
    ));
    assert!(
        rollout
            .record_effect(ExternalEffect {
                effect_id: "eff-rev-1".to_owned(),
                description: "warmed local cache".to_owned(),
                reversible: true,
                compensating_operation: None,
            })
            .is_ok()
    );
    assert_eq!(rollout.active_effect_count(), 2);

    // Rollback restores rev 1 and reports rev 2's effects honestly
    let rb = rollout.rollback();
    assert!(rb.is_ok());
    if let Ok(outcome) = rb {
        assert_eq!(outcome.restored.revision(), 1);
        assert_eq!(outcome.superseded.revision(), 2);
        assert!(outcome.has_irreversible_effects());
        assert!(outcome.requires_compensation());
        assert_eq!(
            outcome.compensations_required,
            vec!["revoke-federation-lease".to_owned()]
        );
        assert_eq!(outcome.reversible_effects.len(), 1);
    }

    // Reusing rev 2 after rollback must be rejected by high-water mark
    assert!(matches!(
        rollout.stage(&doc2, &adapters),
        Err(RolloutError::RevisionNotAdvanced {
            active: 1,
            highest_committed: 2,
            candidate: 2,
        })
    ));

    // Different config_id must be rejected
    assert!(matches!(
        rollout.stage(&other_cfg, &adapters),
        Err(RolloutError::ConfigIdMismatch { .. })
    ));

    // Strictly advancing to rev 3 succeeds
    assert!(rollout.stage(&doc3, &adapters).is_ok());
    assert!(rollout.commit().is_ok());
    assert_eq!(rollout.highest_committed(), Some(3));
}

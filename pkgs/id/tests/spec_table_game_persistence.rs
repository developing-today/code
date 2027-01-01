//! Spec-derived test table for `id_core::game_persistence` (Refs #20793, #20785).
//!
//! Covers:
//! - `InstancePersistencePolicy` tier rank, wire label, durability/liveness
//!   lease domains, `require_durability_lease_domain` fail-closed refusal for
//!   local-owned tiers, and structural validation.
//! - `PolicyTransitionRecord::new` classification (`Promote`, `UpdateSameTier`,
//!   `AuditedDemote`) and fail-closed `DemotionNotAuthorized` when
//!   `allow_demotion == false`.
//! - `AutoSaveCheckpoint` deterministic `checkpoint_digest` and `validate_next`
//!   monotonicity/chain/epoch checks.
//! - `validate_identifier`, `validate_reason`, and `validate_autosave_payload`
//!   boundary checks.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::game_persistence::{
    AutoSaveCheckpoint, GamePersistenceError, InstancePersistencePolicy, MAX_IDENTIFIER_BYTES,
    MAX_REASON_BYTES, PolicyTransitionKind, PolicyTransitionRecord, validate_autosave_payload,
    validate_identifier, validate_reason,
};
use id_core::jini_lease::LeaseDomain;

fn pinned_policy() -> InstancePersistencePolicy {
    InstancePersistencePolicy::PinnedPermanent {
        pin_reason: "tournament archive".to_owned(),
        pinned_by: [0x22; 32],
        preserve_full_replay: true,
        preserve_all_checkpoints: true,
        replicate_to_hosted: false,
    }
}

#[test]
fn instance_persistence_policy_tier_and_lease_domain_table() {
    let eph = InstancePersistencePolicy::default_ephemeral();
    let auto = InstancePersistencePolicy::default_autosaved();
    let pin = pinned_policy();

    assert_eq!(eph.validate(), Ok(()));
    assert_eq!(auto.validate(), Ok(()));
    assert_eq!(pin.validate(), Ok(()));

    let rows: &[(
        &InstancePersistencePolicy,
        &str,
        u8,
        bool,
        bool,
        Option<LeaseDomain>,
        LeaseDomain,
    )] = &[
        (
            &eph,
            "ephemeral",
            0,
            false,
            false,
            Some(LeaseDomain::WorldSession),
            LeaseDomain::WorldSession,
        ),
        (
            &auto,
            "auto_saved",
            1,
            false,
            true,
            None,
            LeaseDomain::WriteEpoch,
        ),
        (
            &pin,
            "pinned_permanent",
            2,
            true,
            true,
            None,
            LeaseDomain::WriteEpoch,
        ),
    ];

    for &(policy, label, rank, is_pinned, is_local, dur_domain, writer_domain) in rows {
        assert_eq!(policy.kind_str(), label);
        assert_eq!(policy.tier_rank(), rank);
        assert_eq!(policy.is_pinned_permanent(), is_pinned);
        assert_eq!(policy.is_local_non_expiring(), is_local);
        assert_eq!(policy.durability_lease_domain(), dur_domain);
        assert_eq!(policy.writer_liveness_lease_domain(), writer_domain);
    }

    assert_eq!(
        eph.require_durability_lease_domain(),
        Ok(LeaseDomain::WorldSession)
    );
    assert_eq!(
        auto.require_durability_lease_domain(),
        Err(GamePersistenceError::LocalOwnershipCannotExpire {
            policy: "auto_saved",
        })
    );
    assert_eq!(
        pin.require_durability_lease_domain(),
        Err(GamePersistenceError::LocalOwnershipCannotExpire {
            policy: "pinned_permanent",
        })
    );

    assert!(eph.is_promotion_to(&auto));
    assert!(auto.is_promotion_to(&pin));
    assert!(pin.is_demotion_to(&auto));
    assert!(auto.is_demotion_to(&eph));
    assert!(!auto.is_promotion_to(&auto));
    assert!(!auto.is_demotion_to(&auto));
}

#[test]
fn policy_transition_record_classification_and_demotion_guard() {
    let eph = InstancePersistencePolicy::default_ephemeral();
    let auto = InstancePersistencePolicy::default_autosaved();
    let actor = [0x99; 32];

    // Promotion succeeds without allow_demotion.
    let Ok(promote) = PolicyTransitionRecord::new(
        "inst-1",
        1,
        eph.clone(),
        auto.clone(),
        "enable autosave",
        actor,
        false,
        1_000,
    ) else {
        panic!("promotion must succeed");
    };
    assert_eq!(promote.kind, PolicyTransitionKind::Promote);

    // Same-tier update classifies as UpdateSameTier.
    let Ok(same) = PolicyTransitionRecord::new(
        "inst-1",
        2,
        auto.clone(),
        auto.clone(),
        "tune cadence",
        actor,
        false,
        2_000,
    ) else {
        panic!("same-tier update must succeed");
    };
    assert_eq!(same.kind, PolicyTransitionKind::UpdateSameTier);

    // Demotion fails closed when allow_demotion is false.
    assert_eq!(
        PolicyTransitionRecord::new(
            "inst-1",
            3,
            auto.clone(),
            eph.clone(),
            "downgrade",
            actor,
            false,
            3_000,
        ),
        Err(GamePersistenceError::DemotionNotAuthorized {
            from: "auto_saved",
            to: "ephemeral",
        })
    );

    // Explicit audited demotion succeeds when allow_demotion is true.
    let Ok(demote) = PolicyTransitionRecord::new(
        "inst-1",
        3,
        auto,
        eph,
        "explicit archive expiry",
        actor,
        true,
        3_000,
    ) else {
        panic!("audited demotion must succeed");
    };
    assert_eq!(demote.kind, PolicyTransitionKind::AuditedDemote);
}

#[test]
fn autosave_checkpoint_chain_and_validation_boundaries() {
    let state1 = [0x11; 32];
    let cp1 = AutoSaveCheckpoint {
        instance_id: "inst-cp".to_owned(),
        app_id: "chess".to_owned(),
        seq: 1,
        tick: 100,
        schema_version: 1,
        state_blake3: state1,
        prev_checkpoint_blake3: None,
        write_lease_epoch: 5,
        saved_at_mono_ms: 10_000,
        payload_blob_id: state1,
        milestone: false,
    };
    assert_eq!(cp1.validate_next(None), Ok(()));
    let d1 = cp1.checkpoint_digest();

    let state2 = [0x22; 32];
    let cp2 = AutoSaveCheckpoint {
        seq: 2,
        tick: 130,
        state_blake3: state2,
        prev_checkpoint_blake3: Some(d1),
        write_lease_epoch: 5,
        saved_at_mono_ms: 25_000,
        payload_blob_id: state2,
        ..cp1.clone()
    };
    assert_eq!(cp2.validate_next(Some(&cp1)), Ok(()));

    // Stale write epoch is rejected.
    let mut stale_epoch = cp2.clone();
    stale_epoch.write_lease_epoch = 4;
    assert_eq!(
        stale_epoch.validate_next(Some(&cp1)),
        Err(GamePersistenceError::StaleWriteEpoch {
            presented: 4,
            active: 5,
        })
    );

    // Broken prev digest is rejected.
    let mut broken_chain = cp2;
    broken_chain.prev_checkpoint_blake3 = Some([0xFF; 32]);
    assert_eq!(
        broken_chain.validate_next(Some(&cp1)),
        Err(GamePersistenceError::CheckpointChainBroken)
    );

    // Identifier, reason, and payload bounds.
    assert!(validate_identifier("id", "valid-id_1").is_ok());
    assert!(validate_identifier("id", "").is_err());
    assert!(validate_identifier("id", &"a".repeat(MAX_IDENTIFIER_BYTES + 1)).is_err());
    assert!(validate_reason("reason", "valid reason").is_ok());
    assert!(validate_reason("reason", &"r".repeat(MAX_REASON_BYTES + 1)).is_err());
    assert!(validate_autosave_payload(b"state").is_ok());
    assert!(validate_autosave_payload(&[]).is_err());
}

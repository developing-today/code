//! Property-based tests for federation key lifecycle, revocation registry,
//! and replay guard invariants (`b01_key_lifecycle`, `b02_key_revocation`,
//! `b03_replay_guard`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b01_key_lifecycle::{KeyLineage, LifecycleError};
use id_sync::federation::slices::b02_key_revocation::{
    AffectCause, Decision, DenyReason, HistoricalValidity, RecordStatus, RevalidationEvidence,
    RevalidationMethod, RevocationError, RevocationReason, RevocationRecord, RevocationRegistry,
    RevocationSubject,
};
use id_sync::federation::slices::b03_replay_guard::{
    FreshnessWindow, PresentedEvent, ReplayError, ReplayGuard,
};
use proptest::prelude::*;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `KeyLineage` enforces unique enrollment, strictly monotonic rotations,
    /// overlap window boundaries (`valid_from` inclusive, `valid_until`
    /// exclusive), and exact generation attribution on signature verification.
    #[test]
    fn key_lineage_rotation_overlap_and_attribution_invariants(
        seed1 in 1u8..=100,
        seed2 in 101u8..=200,
        t_enroll in 100u64..10_000,
        delta in 1u64..5_000,
        overlap in 1u64..2_000,
        msg in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let k1 = signing_key(seed1);
        let k2 = signing_key(seed2);
        let vk1 = k1.verifying_key().to_bytes();
        let vk2 = k2.verifying_key().to_bytes();

        let mut lineage = KeyLineage::new();
        prop_assert_eq!(
            lineage.rotate(vk2, t_enroll, overlap),
            Err(LifecycleError::NotEnrolled)
        );
        prop_assert_eq!(lineage.enroll(vk1, t_enroll), Ok(1));
        prop_assert_eq!(
            lineage.enroll(vk2, t_enroll + 1),
            Err(LifecycleError::AlreadyEnrolled)
        );
        prop_assert_eq!(
            lineage.rotate(vk1, t_enroll + delta, overlap),
            Err(LifecycleError::DuplicateKey)
        );
        prop_assert!(matches!(
            lineage.rotate(vk2, t_enroll, overlap),
            Err(LifecycleError::NonMonotonicRotation { .. })
        ), "expected Err(NonMonotonicRotation)");

        let t_rot = t_enroll + delta;
        prop_assert_eq!(lineage.rotate(vk2, t_rot, overlap), Ok(2));
        prop_assert_eq!(lineage.generations().len(), 2);
        prop_assert_eq!(lineage.current().unwrap().generation, 2);

        let sig1 = k1.sign(&msg).to_bytes();
        let sig2 = k2.sign(&msg).to_bytes();

        // Generation 1 verifies before and during overlap, fails at t_rot + overlap.
        let attr1 = lineage.verify_at(&vk1, &msg, &sig1, t_rot + overlap - 1).unwrap();
        prop_assert_eq!(attr1.generation, 1);
        prop_assert!(matches!(
            lineage.verify_at(&vk1, &msg, &sig1, t_rot + overlap),
            Err(LifecycleError::KeyNotValidAtTime { generation: 1, .. })
        ), "expected Err(KeyNotValidAtTime)");

        // Generation 2 fails before t_rot and verifies at t_rot.
        prop_assert!(matches!(
            lineage.verify_at(&vk2, &msg, &sig2, t_rot - 1),
            Err(LifecycleError::KeyNotValidAtTime { generation: 2, .. })
        ), "expected Err(KeyNotValidAtTime)");
        let attr2 = lineage.verify_at(&vk2, &msg, &sig2, t_rot).unwrap();
        prop_assert_eq!(attr2.generation, 2);
    }

    /// `RevocationRegistry` blocks revoked keys/peers, flags prior records and
    /// quarantines records admitted under a late revocation, rejects inverted
    /// intervals, and clears records via independent witness or unrevoked
    /// re-attestation.
    #[test]
    fn revocation_registry_quarantine_flagging_and_revalidation_invariants(
        key_seed in 1u8..=80,
        attest_seed in 81u8..=160,
        t_prior in 100u64..1_000,
        gap in 10u64..500,
        bytes in prop::collection::vec(any::<u8>(), 1..48),
    ) {
        let key = signing_key(key_seed);
        let vk = key.verifying_key().to_bytes();
        let attest_key = signing_key(attest_seed);
        let attest_vk = attest_key.verifying_key().to_bytes();

        let mut reg = RevocationRegistry::new();
        let t_eff = t_prior + gap;
        let t_under = t_eff + 5;

        prop_assert_eq!(
            reg.admit(
                "rec-prior".to_owned(),
                vk,
                "peer-1".to_owned(),
                t_prior,
                1,
                None,
                bytes.clone(),
            ),
            Ok(())
        );
        prop_assert_eq!(
            reg.admit(
                "rec-under".to_owned(),
                vk,
                "peer-1".to_owned(),
                t_under,
                1,
                None,
                bytes.clone(),
            ),
            Ok(())
        );

        // Inverted interval must be rejected.
        let bad_rev = RevocationRecord {
            record_id: "rev-bad".to_owned(),
            subject: RevocationSubject::Key(vk),
            effective_from: t_eff,
            effective_until: Some(t_eff),
            reason: RevocationReason::AdministrativeDisable,
            recorded_at: t_under + 1,
        };
        prop_assert!(matches!(
            reg.apply_revocation(bad_rev),
            Err(RevocationError::InvertedInterval { .. })
        ), "expected Err(InvertedInterval)");

        // Indefinite key compromise flags rec-prior and quarantines rec-under.
        let rev = RevocationRecord {
            record_id: "rev-1".to_owned(),
            subject: RevocationSubject::Key(vk),
            effective_from: t_eff,
            effective_until: None,
            reason: RevocationReason::KeyCompromise,
            recorded_at: t_under + 2,
        };
        let touched = reg.apply_revocation(rev).unwrap();
        prop_assert_eq!(touched.len(), 2);
        prop_assert_eq!(
            reg.admission_decision(&vk, "peer-1", t_eff),
            Decision::Deny(DenyReason::RevokedKey)
        );

        let prior = reg.find_record("rec-prior").unwrap();
        prop_assert!(matches!(
            prior.status,
            RecordStatus::Flagged {
                cause: AffectCause::AdmittedBeforeRevocation,
                ..
            }
        ), "expected AdmittedBeforeRevocation");
        prop_assert!(prior.status.is_releasable());
        prop_assert_eq!(prior.status.historical_validity(), HistoricalValidity::Indeterminate);

        let under = reg.find_record("rec-under").unwrap();
        prop_assert!(matches!(
            under.status,
            RecordStatus::Quarantined {
                cause: AffectCause::AdmittedUnderRevocation,
                ..
            }
        ), "expected AdmittedUnderRevocation");
        prop_assert!(!under.status.is_releasable());

        // Independent witness covering t_prior clears rec-prior.
        prop_assert_eq!(
            reg.revalidate(
                "rec-prior",
                &RevalidationEvidence::WitnessedGoodThrough { through: t_prior },
                t_under + 10,
            ),
            Ok(RevalidationMethod::IndependentWitness)
        );
        prop_assert_eq!(
            reg.find_record("rec-prior").unwrap().status.historical_validity(),
            HistoricalValidity::Valid
        );

        // Fresh re-attestation under unrevoked attest_key clears rec-under.
        let sig = attest_key.sign(&bytes).to_bytes();
        prop_assert_eq!(
            reg.revalidate(
                "rec-under",
                &RevalidationEvidence::Reattested {
                    key: attest_vk,
                    signature: sig,
                },
                t_under + 11,
            ),
            Ok(RevalidationMethod::Reattestation)
        );
        prop_assert!(reg.find_record("rec-under").unwrap().status.is_releasable());
    }

    /// `ReplayGuard` enforces all-zero ID refusal, freshness boundaries,
    /// replay vs. binding conflict detection, ledger saturation, and monotonic
    /// clock progression.
    #[test]
    fn replay_guard_window_saturation_and_clock_monotonicity_invariants(
        id1_seed in 1u8..=80,
        id2_seed in 81u8..=160,
        id3_seed in 161u8..=240,
        max_age in 10u64..1_000,
        max_skew in 1u64..100,
        now in 2_000u64..50_000,
    ) {
        let win = FreshnessWindow {
            max_age,
            max_future_skew: max_skew,
        };
        let mut guard = ReplayGuard::new(win, 2);

        // All-zero event ID is always malformed.
        let zero_evt = PresentedEvent {
            event_id: [0u8; 32],
            payload_digest: [1u8; 32],
            issued_at: now,
        };
        prop_assert!(matches!(
            guard.admit(zero_evt, now),
            Err(ReplayError::MalformedEnvelope { .. })
        ), "expected Err(MalformedEnvelope)");

        // Too far in future -> NotYetValid.
        let future_evt = PresentedEvent {
            event_id: [id1_seed; 32],
            payload_digest: [2u8; 32],
            issued_at: now + max_skew + 1,
        };
        prop_assert!(matches!(
            guard.admit(future_evt, now),
            Err(ReplayError::NotYetValid { .. })
        ), "expected Err(NotYetValid)");

        // Too old -> Expired.
        let old_evt = PresentedEvent {
            event_id: [id1_seed; 32],
            payload_digest: [2u8; 32],
            issued_at: now - max_age - 1,
        };
        prop_assert!(matches!(
            guard.admit(old_evt, now),
            Err(ReplayError::Expired { .. })
        ), "expected Err(Expired)");

        // Valid admission, replay, and binding conflict.
        let e1 = PresentedEvent {
            event_id: [id1_seed; 32],
            payload_digest: [0x10; 32],
            issued_at: now,
        };
        let acc1 = guard.admit(e1.clone(), now).unwrap();
        prop_assert_eq!(acc1.fresh_until, win.fresh_until(now));
        prop_assert!(matches!(guard.admit(e1, now), Err(ReplayError::Replay { .. })), "expected Err(Replay)");

        let e1_conflict = PresentedEvent {
            event_id: [id1_seed; 32],
            payload_digest: [0x11; 32],
            issued_at: now,
        };
        prop_assert!(matches!(
            guard.admit(e1_conflict, now),
            Err(ReplayError::BindingConflict { .. })
        ), "expected Err(BindingConflict)");

        // Fill capacity (2), then 3rd distinct event hits LedgerSaturated.
        let e2 = PresentedEvent {
            event_id: [id2_seed; 32],
            payload_digest: [0x20; 32],
            issued_at: now,
        };
        prop_assert!(guard.admit(e2, now).is_ok());
        prop_assert_eq!(guard.ledger_len(), 2);

        let e3 = PresentedEvent {
            event_id: [id3_seed; 32],
            payload_digest: [0x30; 32],
            issued_at: now,
        };
        prop_assert_eq!(
            guard.admit(e3.clone(), now),
            Err(ReplayError::LedgerSaturated { capacity: 2 })
        );

        // Regressing logical clock is refused fail-closed.
        prop_assert!(matches!(
            guard.admit(e3, now - 1),
            Err(ReplayError::ClockRegressed { .. })
        ), "expected Err(ClockRegressed)");
    }
}

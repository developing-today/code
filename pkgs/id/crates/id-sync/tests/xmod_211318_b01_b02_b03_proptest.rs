//! Cross-module property-based tests for federation slices
//! `b01_key_lifecycle`, `b02_key_revocation`, and `b03_replay_guard`.
//!
//! Run tag: 20261222-211318 (Rank 2, hash prefix 6c26384a981c).

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b01_key_lifecycle::{KeyLineage, LifecycleError};
use id_sync::federation::slices::b02_key_revocation::{
    AffectCause, Decision, DenyReason, RecordStatus, RevalidationEvidence, RevalidationMethod,
    RevocationError, RevocationReason, RevocationRecord, RevocationRegistry, RevocationSubject,
};
use id_sync::federation::slices::b03_replay_guard::{
    FreshnessWindow, PresentedEvent, ReplayError, ReplayGuard,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn prop_b01_lineage_enroll_rotate_and_historical_attribution(
        seed1 in any::<[u8; 32]>(),
        seed2 in any::<[u8; 32]>(),
        t0 in 10u64..1000u64,
        dt in 1u64..500u64,
        overlap in 0u64..200u64,
        msg in proptest::collection::vec(any::<u8>(), 0..64),
    ) {
        prop_assume!(seed1 != seed2);
        let sk1 = SigningKey::from_bytes(&seed1);
        let vk1 = sk1.verifying_key().to_bytes();
        let sk2 = SigningKey::from_bytes(&seed2);
        let vk2 = sk2.verifying_key().to_bytes();

        let mut lineage = KeyLineage::new();
        // Rotating before enroll fails with NotEnrolled.
        prop_assert_eq!(lineage.rotate(vk2, t0 + dt, overlap), Err(LifecycleError::NotEnrolled));

        // Enroll gen 1; second enroll fails with AlreadyEnrolled.
        prop_assert_eq!(lineage.enroll(vk1, t0), Ok(1));
        prop_assert_eq!(lineage.enroll(vk2, t0 + 1), Err(LifecycleError::AlreadyEnrolled));

        // Non-monotonic rotation and duplicate key are rejected.
        prop_assert_eq!(
            lineage.rotate(vk2, t0, overlap),
            Err(LifecycleError::NonMonotonicRotation { current_from: t0, at: t0 })
        );
        prop_assert_eq!(lineage.rotate(vk1, t0 + dt, overlap), Err(LifecycleError::DuplicateKey));

        // Valid rotation to gen 2 at t1 = t0 + dt.
        let t1 = t0 + dt;
        prop_assert_eq!(lineage.rotate(vk2, t1, overlap), Ok(2));
        prop_assert_eq!(lineage.generations().len(), 2);

        // Historical signature by gen 1 at t0 remains attributable to gen 1 after rotation.
        let sig1 = sk1.sign(&msg).to_bytes();
        let attr1 = lineage.verify_at(&vk1, &msg, &sig1, t0);
        prop_assert!(attr1.is_ok());
        if let Ok(a) = attr1 {
            prop_assert_eq!(a.generation, 1);
            prop_assert_eq!(a.fingerprint.len(), 64);
        }

        // Gen 1 is rejected at or after t1 + overlap.
        let after_overlap = t1.saturating_add(overlap);
        prop_assert_eq!(
            lineage.verify_at(&vk1, &msg, &sig1, after_overlap),
            Err(LifecycleError::KeyNotValidAtTime { generation: 1, at: after_overlap })
        );

        // Gen 2 is rejected before t1 and accepted at t1.
        let sig2 = sk2.sign(&msg).to_bytes();
        prop_assert_eq!(
            lineage.verify_at(&vk2, &msg, &sig2, t1 - 1),
            Err(LifecycleError::KeyNotValidAtTime { generation: 2, at: t1 - 1 })
        );
        let attr2 = lineage.verify_at(&vk2, &msg, &sig2, t1);
        prop_assert!(attr2.is_ok());
        if let Ok(a) = attr2 {
            prop_assert_eq!(a.generation, 2);
        }
    }

    #[test]
    fn prop_b02_revocation_sweep_and_revalidation_invariants(
        seed_revoked in any::<[u8; 32]>(),
        seed_good in any::<[u8; 32]>(),
        t_before in 10u64..100u64,
        t_from in 100u64..200u64,
        t_during_off in 0u64..50u64,
        payload in proptest::collection::vec(any::<u8>(), 1..64),
    ) {
        prop_assume!(seed_revoked != seed_good);
        let sk_rev = SigningKey::from_bytes(&seed_revoked);
        let vk_rev = sk_rev.verifying_key().to_bytes();
        let sk_good = SigningKey::from_bytes(&seed_good);
        let vk_good = sk_good.verifying_key().to_bytes();

        let t_during = t_from + t_during_off;
        let t_until = t_during + 50;

        let mut reg = RevocationRegistry::new();
        prop_assert_eq!(
            reg.admit("rec-before".to_owned(), vk_rev, "peer-a".to_owned(), t_before, 1, None, payload.clone()),
            Ok(())
        );
        prop_assert_eq!(
            reg.admit("rec-during".to_owned(), vk_rev, "peer-a".to_owned(), t_during, 1, None, payload.clone()),
            Ok(())
        );
        prop_assert_eq!(
            reg.admit("rec-after".to_owned(), vk_rev, "peer-a".to_owned(), t_until, 1, None, payload.clone()),
            Ok(())
        );

        // Inverted interval is rejected.
        let inverted = RevocationRecord {
            record_id: "inv".to_owned(),
            subject: RevocationSubject::Key(vk_rev),
            effective_from: t_until,
            effective_until: Some(t_from),
            reason: RevocationReason::AdministrativeDisable,
            recorded_at: t_until + 1,
        };
        prop_assert!(!inverted.interval_valid());
        prop_assert_eq!(
            reg.apply_revocation(inverted),
            Err(RevocationError::InvertedInterval { from: t_until, until: t_from })
        );

        // Apply valid bounded revocation [t_from, t_until).
        let rev = RevocationRecord {
            record_id: "rev-1".to_owned(),
            subject: RevocationSubject::Key(vk_rev),
            effective_from: t_from,
            effective_until: Some(t_until),
            reason: RevocationReason::KeyCompromise,
            recorded_at: t_until + 10,
        };
        prop_assert!(rev.interval_valid());
        prop_assert!(rev.covers(t_during));
        prop_assert!(!rev.covers(t_before));
        prop_assert!(!rev.covers(t_until));

        let affected = reg.apply_revocation(rev);
        prop_assert_eq!(affected, Ok(vec!["rec-before".to_owned(), "rec-during".to_owned()]));

        // Check swept statuses: rec-before Flagged, rec-during Quarantined, rec-after untouched Accepted.
        if let Some(r) = reg.find_record("rec-before") {
            prop_assert!(matches!(
                r.status,
                RecordStatus::Flagged { cause: AffectCause::AdmittedBeforeRevocation, .. }
            ), "expected AdmittedBeforeRevocation");
        }
        if let Some(r) = reg.find_record("rec-during") {
            prop_assert!(matches!(
                r.status,
                RecordStatus::Quarantined { cause: AffectCause::AdmittedUnderRevocation, .. }
            ), "expected AdmittedUnderRevocation");
        }
        if let Some(r) = reg.find_record("rec-after") {
            prop_assert_eq!(r.status.clone(), RecordStatus::Accepted);
        }

        // Admission during [t_from, t_until) is denied with RevokedKey.
        prop_assert_eq!(
            reg.admission_decision(&vk_rev, "peer-a", t_during),
            Decision::Deny(DenyReason::RevokedKey)
        );
        prop_assert_eq!(
            reg.admit("rec-blocked".to_owned(), vk_rev, "peer-a".to_owned(), t_during, 1, None, payload.clone()),
            Err(RevocationError::RevokedKey)
        );

        // Insufficient witness fails; sufficient witness clears rec-before.
        prop_assert_eq!(
            reg.revalidate(
                "rec-before",
                &RevalidationEvidence::WitnessedGoodThrough { through: t_before - 1 },
                t_until + 20,
            ),
            Err(RevocationError::InsufficientWitness {
                through: t_before - 1,
                admitted_at: t_before,
            })
        );
        prop_assert_eq!(
            reg.revalidate(
                "rec-before",
                &RevalidationEvidence::WitnessedGoodThrough { through: t_before },
                t_until + 20,
            ),
            Ok(RevalidationMethod::IndependentWitness)
        );

        // Re-attestation under unrevoked key clears rec-during.
        let attest_sig = sk_good.sign(&payload).to_bytes();
        prop_assert_eq!(
            reg.revalidate(
                "rec-during",
                &RevalidationEvidence::Reattested {
                    key: vk_good,
                    signature: attest_sig,
                },
                t_until + 20,
            ),
            Ok(RevalidationMethod::Reattestation)
        );
    }

    #[test]
    fn prop_b03_replay_guard_freshness_monotonicity_and_saturation(
        id1 in any::<[u8; 32]>(),
        id2 in any::<[u8; 32]>(),
        p1 in any::<[u8; 32]>(),
        p2 in any::<[u8; 32]>(),
        now in 100u64..10_000u64,
        max_age in 10u64..200u64,
        max_skew in 0u64..50u64,
    ) {
        prop_assume!(id1 != [0u8; 32] && id2 != [0u8; 32] && id1 != id2 && p1 != p2);
        let window = FreshnessWindow {
            max_age,
            max_future_skew: max_skew,
        };
        let mut guard = ReplayGuard::new(window, 1);

        // All-zero event_id is always MalformedEnvelope.
        prop_assert_eq!(
            guard.admit(
                PresentedEvent { event_id: [0u8; 32], payload_digest: p1, issued_at: now },
                now,
            ),
            Err(ReplayError::MalformedEnvelope { event_id: [0u8; 32] })
        );

        // Future skew exceeded -> NotYetValid.
        let too_future = now.saturating_add(max_skew).saturating_add(1);
        prop_assert_eq!(
            guard.admit(
                PresentedEvent { event_id: id1, payload_digest: p1, issued_at: too_future },
                now,
            ),
            Err(ReplayError::NotYetValid {
                issued_at: too_future,
                now,
                max_future_skew: max_skew,
            })
        );

        // Fresh admission succeeds and fills capacity=1 ledger.
        let ev1 = PresentedEvent { event_id: id1, payload_digest: p1, issued_at: now };
        let acc = guard.admit(ev1, now);
        prop_assert!(acc.is_ok());
        prop_assert_eq!(guard.ledger_len(), 1);

        // Backwards clock fails closed with ClockRegressed.
        prop_assert_eq!(
            guard.admit(ev1, now - 1),
            Err(ReplayError::ClockRegressed { highest_now: now, now: now - 1 })
        );

        // Exact replay fails with Replay; same id with different payload fails with BindingConflict.
        prop_assert_eq!(
            guard.admit(ev1, now),
            Err(ReplayError::Replay { event_id: id1, first_seen_at: now })
        );
        prop_assert_eq!(
            guard.admit(PresentedEvent { event_id: id1, payload_digest: p2, issued_at: now }, now),
            Err(ReplayError::BindingConflict { event_id: id1, first_seen_at: now })
        );

        // Distinct fresh event while capacity=1 is full fails with LedgerSaturated.
        let ev2_same_now = PresentedEvent { event_id: id2, payload_digest: p2, issued_at: now };
        prop_assert_eq!(
            guard.admit(ev2_same_now, now),
            Err(ReplayError::LedgerSaturated { capacity: 1 })
        );

        // Advancing now past fresh_until prunes ev1 and allows ev2; re-presenting ev1 is Expired.
        let later = window.fresh_until(now).saturating_add(1);
        prop_assert_eq!(
            guard.admit(ev1, later),
            Err(ReplayError::Expired { issued_at: now, now: later, max_age })
        );
        let ev2_later = PresentedEvent { event_id: id2, payload_digest: p2, issued_at: later };
        prop_assert!(guard.admit(ev2_later, later).is_ok());
        prop_assert_eq!(guard.ledger_len(), 1);
    }
}

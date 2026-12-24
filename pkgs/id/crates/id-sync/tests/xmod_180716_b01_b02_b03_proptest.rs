//! Cross-module property-based tests for B01 key lifecycle, B02 key revocation,
//! and B03 replay guard (#10183, #10204, #10206, #9110).
//!
//! Producer batch `20261222-180716` (seed `83a792d64aec13e8d7f011487ddd54f27141f3b0260353bf11213e52571dd505`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b01_key_lifecycle::{KeyLineage, LifecycleError};
use id_sync::federation::slices::b02_key_revocation::{
    Decision, DenyReason, RecordStatus, RevocationError, RevocationReason, RevocationRecord,
    RevocationRegistry, RevocationSubject,
};
use id_sync::federation::slices::b03_replay_guard::{
    FreshnessWindow, PresentedEvent, ReplayError, ReplayGuard,
};
use proptest::prelude::*;

fn make_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn b01_lineage_rotation_overlap_and_attribution(
        seed1 in 1_u8..120_u8,
        seed2 in 121_u8..240_u8,
        t0 in 100_u64..1_000_u64,
        delta in 1_u64..500_u64,
        overlap in 0_u64..300_u64,
        msg in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let k1 = make_key(seed1);
        let k2 = make_key(seed2);
        let vk1 = k1.verifying_key().to_bytes();
        let vk2 = k2.verifying_key().to_bytes();
        let t1 = t0.saturating_add(delta);

        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.enroll(vk1, t0), Ok(1));
        prop_assert_eq!(lineage.enroll(vk2, t1), Err(LifecycleError::AlreadyEnrolled));

        // Non-monotonic rotation and duplicate key rotation both fail closed.
        prop_assert_eq!(
            lineage.rotate(vk2, t0, overlap),
            Err(LifecycleError::NonMonotonicRotation { current_from: t0, at: t0 })
        );
        prop_assert_eq!(
            lineage.rotate(vk1, t1, overlap),
            Err(LifecycleError::DuplicateKey)
        );

        prop_assert_eq!(lineage.rotate(vk2, t1, overlap), Ok(2));

        let sig1 = k1.sign(&msg).to_bytes();
        let sig2 = k2.sign(&msg).to_bytes();

        // Historical attribution under generation 1 remains valid at t0 and at t1 + overlap.
        let attr_t0 = lineage.verify_at(&vk1, &msg, &sig1, t0).expect("gen 1 valid at t0");
        prop_assert_eq!(attr_t0.generation, 1);
        // Production KeyGeneration::covers is half-open: valid_until is
        // exclusive (b01_key_lifecycle.rs covers(): at < until), and rotate
        // sets valid_until = t1 + overlap, so gen 1 is already invalid at
        // the overlap end itself.
        prop_assert_eq!(
            lineage.verify_at(&vk1, &msg, &sig1, t1.saturating_add(overlap)),
            Err(LifecycleError::KeyNotValidAtTime { generation: 1, at: t1.saturating_add(overlap) })
        );

        // Strictly past overlap, generation 1 is rejected.
        let past = t1.saturating_add(overlap).saturating_add(1);
        prop_assert_eq!(
            lineage.verify_at(&vk1, &msg, &sig1, past),
            Err(LifecycleError::KeyNotValidAtTime { generation: 1, at: past })
        );

        // Generation 2 is rejected before t1 and accepted at and after t1.
        prop_assert_eq!(
            lineage.verify_at(&vk2, &msg, &sig2, t0),
            Err(LifecycleError::KeyNotValidAtTime { generation: 2, at: t0 })
        );
        let attr2 = lineage.verify_at(&vk2, &msg, &sig2, past).expect("gen 2 valid after t1");
        prop_assert_eq!(attr2.generation, 2);
    }

    #[test]
    fn b02_revocation_sweep_boundaries_and_interval_validation(
        key_byte in 1_u8..250_u8,
        t_before in 10_u64..500_u64,
        gap in 1_u64..200_u64,
        span in 1_u64..200_u64,
    ) {
        let key = [key_byte; 32];
        let eff_from = t_before.saturating_add(gap);
        let eff_until = eff_from.saturating_add(span);

        let mut reg = RevocationRegistry::new();
        prop_assert!(reg.admit("rec-before".to_owned(), key, "peer-1".to_owned(), t_before, 1, None, b"a".to_vec()).is_ok());
        prop_assert!(reg.admit("rec-during".to_owned(), key, "peer-1".to_owned(), eff_from, 1, None, b"b".to_vec()).is_ok());

        // Inverted interval (effective_until <= effective_from) fails closed.
        let bad_rev = RevocationRecord {
            record_id: "rev-bad".to_owned(),
            subject: RevocationSubject::Key(key),
            effective_from: eff_from,
            effective_until: Some(eff_from),
            reason: RevocationReason::KeyCompromise,
            recorded_at: eff_from,
        };
        prop_assert_eq!(
            reg.apply_revocation(bad_rev),
            Err(RevocationError::InvertedInterval { from: eff_from, until: eff_from })
        );

        // Valid bounded revocation flags pre-effective record and quarantines in-interval record.
        let rev = RevocationRecord {
            record_id: "rev-1".to_owned(),
            subject: RevocationSubject::Key(key),
            effective_from: eff_from,
            effective_until: Some(eff_until),
            reason: RevocationReason::KeyCompromise,
            recorded_at: eff_from.saturating_add(1),
        };
        let affected = reg.apply_revocation(rev).expect("valid revocation applies");
        prop_assert_eq!(affected, vec!["rec-before".to_owned(), "rec-during".to_owned()]);

        let rec_before = reg.find_record("rec-before").expect("rec-before present");
        let rec_during = reg.find_record("rec-during").expect("rec-during present");
        prop_assert!(matches!(rec_before.status, RecordStatus::Flagged { .. }), "expected Flagged");
        prop_assert!(matches!(rec_during.status, RecordStatus::Quarantined { .. }), "expected Quarantined");

        // Blocked inside [eff_from, eff_until), allowed at eff_until (exclusive).
        prop_assert_eq!(reg.admission_decision(&key, "peer-1", eff_from), Decision::Deny(DenyReason::RevokedKey));
        prop_assert_eq!(reg.relay_decision(&key, "peer-1", eff_from), Decision::Deny(DenyReason::RevokedKey));
        prop_assert_eq!(reg.admission_decision(&key, "peer-1", eff_until), Decision::Allow);
    }

    #[test]
    fn b03_replay_guard_freshness_conflict_and_clock_monotonicity(
        ev_byte in 1_u8..255_u8,
        payload_byte in any::<u8>(),
        now in 1_000_u64..10_000_u64,
        max_age in 10_u64..500_u64,
        max_skew in 5_u64..100_u64,
    ) {
        let window = FreshnessWindow {
            max_age,
            max_future_skew: max_skew,
        };
        let mut guard = ReplayGuard::new(window, 16);

        // Zero event_id is always malformed.
        let zero = PresentedEvent {
            event_id: [0; 32],
            payload_digest: [payload_byte; 32],
            issued_at: now,
        };
        prop_assert_eq!(guard.admit(zero, now), Err(ReplayError::MalformedEnvelope { event_id: [0; 32] }));

        // Valid fresh event admits once.
        let ev = PresentedEvent {
            event_id: [ev_byte; 32],
            payload_digest: [payload_byte; 32],
            issued_at: now,
        };
        prop_assert!(guard.admit(ev, now).is_ok());

        // Identical presentation is Replay; changed payload digest is BindingConflict.
        prop_assert_eq!(
            guard.admit(ev, now),
            Err(ReplayError::Replay { event_id: ev.event_id, first_seen_at: now })
        );
        let conflict = PresentedEvent {
            event_id: ev.event_id,
            payload_digest: [payload_byte.wrapping_add(1); 32],
            issued_at: now,
        };
        prop_assert_eq!(
            guard.admit(conflict, now),
            Err(ReplayError::BindingConflict { event_id: ev.event_id, first_seen_at: now })
        );

        // Regressed clock fails closed.
        prop_assert_eq!(
            guard.admit(ev, now - 1),
            Err(ReplayError::ClockRegressed { highest_now: now, now: now - 1 })
        );

        // Future skew and expiry boundaries fail closed.
        let too_new = PresentedEvent {
            event_id: [ev_byte.wrapping_add(1).max(1); 32],
            payload_digest: [payload_byte; 32],
            issued_at: now + max_skew + 1,
        };
        prop_assert!(matches!(guard.admit(too_new, now), Err(ReplayError::NotYetValid { .. })), "expected NotYetValid");

        let too_old = PresentedEvent {
            event_id: [ev_byte.wrapping_add(2).max(1); 32],
            payload_digest: [payload_byte; 32],
            issued_at: now - max_age - 1,
        };
        prop_assert!(matches!(guard.admit(too_old, now), Err(ReplayError::Expired { .. })), "expected Expired");
    }
}

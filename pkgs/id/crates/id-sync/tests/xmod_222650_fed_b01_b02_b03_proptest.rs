//! Cross-module property-based tests for `federation::slices::{b01_key_lifecycle, b02_key_revocation, b03_replay_guard}`.
//!
//! Producer batch `20261223-222650` (Rank #2, seed `c285782852773acd`).
//! Refs #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::federation::slices::b01_key_lifecycle::{KeyLineage, LifecycleError};
use id_sync::federation::slices::b02_key_revocation::{
    AffectCause, Decision, DenyReason, RecordStatus, RevocationError, RevocationReason,
    RevocationRecord, RevocationRegistry, RevocationSubject,
};
use id_sync::federation::slices::b03_replay_guard::{
    FreshnessWindow, PresentedEvent, ReplayError, ReplayGuard,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `KeyLineage` enforces monotonic rotation, rejects duplicate keys, preserves dual
    /// attribution inside the overlap window, and rejects the superseded key afterward.
    #[test]
    fn b01_key_lineage_rotation_overlap_and_post_window_rejection(
        k1_seed in any::<[u8; 32]>(),
        k2_seed in any::<[u8; 32]>(),
        t0 in 100u64..10_000,
        dt in 1u64..1_000,
        overlap in 0u64..500,
        msg in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let k1 = SigningKey::from_bytes(&k1_seed);
        let k2 = SigningKey::from_bytes(&k2_seed);
        let vk1 = k1.verifying_key().to_bytes();
        let vk2 = k2.verifying_key().to_bytes();
        prop_assume!(vk1 != vk2);

        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.enroll(vk1, t0).unwrap(), 1);
        prop_assert_eq!(lineage.enroll(vk2, t0 + 1), Err(LifecycleError::AlreadyEnrolled));

        let non_mono = matches!(
            lineage.rotate(vk2, t0, overlap),
            Err(LifecycleError::NonMonotonicRotation { .. })
        );
        prop_assert!(non_mono);
        prop_assert_eq!(lineage.rotate(vk1, t0 + dt, overlap), Err(LifecycleError::DuplicateKey));

        let t_rot = t0 + dt;
        prop_assert_eq!(lineage.rotate(vk2, t_rot, overlap).unwrap(), 2);

        let sig1 = k1.sign(&msg).to_bytes();
        let sig2 = k2.sign(&msg).to_bytes();
        prop_assert_eq!(lineage.verify_at(&vk2, &msg, &sig2, t_rot).unwrap().generation, 2);

        if overlap > 0 {
            prop_assert_eq!(lineage.verify_at(&vk1, &msg, &sig1, t_rot).unwrap().generation, 1);
        }
        let expired = matches!(
            lineage.verify_at(&vk1, &msg, &sig1, t_rot + overlap + 1),
            Err(LifecycleError::KeyNotValidAtTime { generation: 1, .. })
        );
        prop_assert!(expired);
    }

    /// `RevocationRegistry::apply_revocation` quarantines records admitted at or after
    /// `effective_from` (within the interval), flags records admitted before it, leaves
    /// other keys untouched, and denies new admissions inside the revoked interval.
    #[test]
    fn b02_revocation_sweep_quarantines_under_revocation_and_flags_prior(
        revoked_key in any::<[u8; 32]>(),
        other_key in any::<[u8; 32]>(),
        t_prior in 10u64..500,
        dt_from in 1u64..500,
        span in 10u64..500,
    ) {
        prop_assume!(revoked_key != other_key);
        let effective_from = t_prior + dt_from;
        let t_under = effective_from;
        let effective_until = effective_from + span;

        let mut reg = RevocationRegistry::new();
        reg.admit(
            "rec-prior".to_owned(),
            revoked_key,
            "peer-a".to_owned(),
            t_prior,
            1,
            Some(t_prior),
            b"prior".to_vec(),
        )
        .unwrap();
        reg.admit(
            "rec-under".to_owned(),
            revoked_key,
            "peer-a".to_owned(),
            t_under,
            1,
            Some(t_under),
            b"under".to_vec(),
        )
        .unwrap();
        reg.admit(
            "rec-other".to_owned(),
            other_key,
            "peer-b".to_owned(),
            t_under,
            1,
            Some(t_under),
            b"other".to_vec(),
        )
        .unwrap();

        let affected = reg
            .apply_revocation(RevocationRecord {
                record_id: "rev-1".to_owned(),
                subject: RevocationSubject::Key(revoked_key),
                effective_from,
                effective_until: Some(effective_until),
                reason: RevocationReason::KeyCompromise,
                recorded_at: effective_from + 1,
            })
            .unwrap();
        prop_assert_eq!(affected, vec!["rec-prior".to_owned(), "rec-under".to_owned()]);

        prop_assert!(matches!(
            reg.find_record("rec-prior").unwrap().status,
            RecordStatus::Flagged { cause: AffectCause::AdmittedBeforeRevocation, .. }
        ), "expected AdmittedBeforeRevocation");
        prop_assert!(matches!(
            reg.find_record("rec-under").unwrap().status,
            RecordStatus::Quarantined { cause: AffectCause::AdmittedUnderRevocation, .. }
        ), "expected AdmittedUnderRevocation");
        prop_assert_eq!(reg.find_record("rec-other").unwrap().status.clone(), RecordStatus::Accepted);

        prop_assert_eq!(
            reg.admission_decision(&revoked_key, "peer-a", effective_from),
            Decision::Deny(DenyReason::RevokedKey)
        );
        prop_assert_eq!(
            reg.admit(
                "rec-blocked".to_owned(),
                revoked_key,
                "peer-a".to_owned(),
                effective_from + 1,
                1,
                None,
                b"blocked".to_vec(),
            ),
            Err(RevocationError::RevokedKey)
        );
    }

    /// `ReplayGuard::admit` rejects all-zero event IDs, enforces exact freshness bounds,
    /// distinguishes `Duplicate` vs `ConflictingBinding`, and fails closed on clock regression.
    #[test]
    fn b03_replay_guard_freshness_duplicate_conflict_and_clock_regression(
        event_id in any::<[u8; 32]>(),
        digest_a in any::<[u8; 32]>(),
        digest_b in any::<[u8; 32]>(),
        now in 1_000u64..100_000,
        max_age in 10u64..500,
        max_future_skew in 0u64..100,
    ) {
        prop_assume!(event_id != [0u8; 32]);
        prop_assume!(digest_a != digest_b);

        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut guard = ReplayGuard::new(window, 16);

        // Zero event_id is always malformed.
        let malformed = guard.admit(
            PresentedEvent {
                event_id: [0u8; 32],
                payload_digest: digest_a,
                issued_at: now,
            },
            now,
        );
        prop_assert!(matches!(malformed, Err(ReplayError::MalformedEnvelope { .. })), "expected MalformedEnvelope");

        let ev = PresentedEvent {
            event_id,
            payload_digest: digest_a,
            issued_at: now,
        };
        let accepted = guard.admit(ev.clone(), now).unwrap();
        prop_assert_eq!(accepted.fresh_until, now.saturating_add(max_age));
        prop_assert_eq!(guard.ledger_len(), 1);

        // Identical re-presentation is Duplicate.
        prop_assert!(matches!(guard.admit(ev, now), Err(ReplayError::Duplicate { .. })), "expected Duplicate");

        // Same event_id with different payload_digest is ConflictingBinding.
        let conflict = guard.admit(
            PresentedEvent {
                event_id,
                payload_digest: digest_b,
                issued_at: now,
            },
            now,
        );
        prop_assert!(matches!(conflict, Err(ReplayError::ConflictingBinding { .. })), "expected ConflictingBinding");

        // Backwards clock must fail closed.
        let regressed = guard.admit(
            PresentedEvent {
                event_id: [1u8; 32],
                payload_digest: digest_b,
                issued_at: now - 1,
            },
            now - 1,
        );
        prop_assert!(matches!(regressed, Err(ReplayError::ClockRegressed { .. })), "expected ClockRegressed");
    }

    /// End-to-end federation pipeline across `b01`, `b02`, and `b03`: rotate from `k1` to `k2`,
    /// revoke `k1`, and verify `k2` signs, passes `KeyLineage`, `RevocationRegistry`, and `ReplayGuard`
    /// while `k1` is blocked at `t_rot`.
    #[test]
    fn cross_module_b01_b02_b03_key_rotation_revocation_and_replay_pipeline(
        k1_seed in any::<[u8; 32]>(),
        k2_seed in any::<[u8; 32]>(),
        ev1_id in any::<[u8; 32]>(),
        ev2_id in any::<[u8; 32]>(),
        t0 in 1_000u64..50_000,
        dt in 5u64..200,
        payload in prop::collection::vec(any::<u8>(), 4..48),
    ) {
        let k1 = SigningKey::from_bytes(&k1_seed);
        let k2 = SigningKey::from_bytes(&k2_seed);
        let vk1 = k1.verifying_key().to_bytes();
        let vk2 = k2.verifying_key().to_bytes();
        prop_assume!(vk1 != vk2);
        prop_assume!(ev1_id != [0u8; 32] && ev2_id != [0u8; 32] && ev1_id != ev2_id);

        let mut lineage = KeyLineage::new();
        let mut rev_reg = RevocationRegistry::new();
        let mut replay = ReplayGuard::new(
            FreshnessWindow {
                max_age: 1_000,
                max_future_skew: 10,
            },
            32,
        );

        lineage.enroll(vk1, t0).unwrap();
        let sig1 = k1.sign(&payload).to_bytes();
        let attr1 = lineage.verify_at(&vk1, &payload, &sig1, t0).unwrap();
        prop_assert_eq!(attr1.generation, 1);

        replay
            .admit(
                PresentedEvent {
                    event_id: ev1_id,
                    payload_digest: vk1,
                    issued_at: t0,
                },
                t0,
            )
            .unwrap();
        rev_reg
            .admit(
                "ev-1".to_owned(),
                vk1,
                "peer-1".to_owned(),
                t0,
                1,
                Some(t0),
                payload.clone(),
            )
            .unwrap();

        let t_rot = t0 + dt;
        lineage.rotate(vk2, t_rot, 50).unwrap();
        rev_reg
            .apply_revocation(RevocationRecord {
                record_id: "rev-k1".to_owned(),
                subject: RevocationSubject::Key(vk1),
                effective_from: t_rot,
                effective_until: None,
                reason: RevocationReason::KeyCompromise,
                recorded_at: t_rot,
            })
            .unwrap();

        prop_assert_eq!(
            rev_reg.admission_decision(&vk1, "peer-1", t_rot),
            Decision::Deny(DenyReason::RevokedKey)
        );
        prop_assert_eq!(
            rev_reg.admission_decision(&vk2, "peer-1", t_rot),
            Decision::Allow
        );

        let sig2 = k2.sign(&payload).to_bytes();
        let attr2 = lineage.verify_at(&vk2, &payload, &sig2, t_rot).unwrap();
        prop_assert_eq!(attr2.generation, 2);

        replay
            .admit(
                PresentedEvent {
                    event_id: ev2_id,
                    payload_digest: vk2,
                    issued_at: t_rot,
                },
                t_rot,
            )
            .unwrap();
        rev_reg
            .admit(
                "ev-2".to_owned(),
                vk2,
                "peer-1".to_owned(),
                t_rot,
                1,
                Some(t_rot),
                payload,
            )
            .unwrap();
        prop_assert_eq!(rev_reg.find_record("ev-2").unwrap().status.clone(), RecordStatus::Accepted);
    }
}

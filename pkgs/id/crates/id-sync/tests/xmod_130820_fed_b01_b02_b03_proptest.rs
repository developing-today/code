//! Property-based tests for federation slices `b01_key_lifecycle`,
//! `b02_key_revocation`, and `b03_replay_guard`
//! (Refs #9110, #10183, #10204, #10206).
//!
//! Covers:
//! - `b01_key_lifecycle::KeyLineage`: enrollment, monotonic rotation with overlap windows,
//!   historical signature attribution across rotations, and rejection of duplicate keys,
//!   non-monotonic rotations, out-of-window timestamps, and tampered signatures.
//! - `b02_key_revocation::RevocationRegistry`: bounded/unbounded revocation intervals,
//!   post-revocation admission denial, retroactive flagging vs. quarantine sweep,
//!   and explicit revalidation via independent witness or unrevoked Ed25519 re-attestation.
//! - `b03_replay_guard::ReplayGuard`: freshness window bounds (`NotYetValid` / `Expired`),
//!   exact at-most-once replay and binding-conflict detection, monotonic clock enforcement
//!   (`ClockRegressed`), null event-id rejection, and fail-closed ledger capacity saturation.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::{Signer as _, SigningKey};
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

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Enrolling generation 1 and rotating to generation 2 preserves historical
    /// attribution for generation 1 inside `[t0, t1 + overlap]` while rejecting
    /// signatures outside each generation's coverage window or with tampered bytes.
    #[test]
    fn prop_b01_key_lineage_rotation_overlap_and_attribution(
        seed1 in any::<[u8; 32]>(),
        seed2 in any::<[u8; 32]>(),
        t0 in 10u64..10_000u64,
        delta in 1u64..1_000u64,
        overlap in 0u64..500u64,
        msg in prop::collection::vec(any::<u8>(), 1..96),
    ) {
        prop_assume!(seed1 != seed2);
        let sk1 = SigningKey::from_bytes(&seed1);
        let sk2 = SigningKey::from_bytes(&seed2);
        let vk1 = sk1.verifying_key().to_bytes();
        let vk2 = sk2.verifying_key().to_bytes();
        prop_assume!(vk1 != vk2);

        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.rotate(vk2, t0, overlap), Err(LifecycleError::NotEnrolled));
        prop_assert_eq!(lineage.enroll(vk1, t0), Ok(1));
        prop_assert_eq!(lineage.enroll(vk2, t0 + 1), Err(LifecycleError::AlreadyEnrolled));

        // Non-monotonic rotation and duplicate key rotation are rejected.
        prop_assert_eq!(
            lineage.rotate(vk2, t0, overlap),
            Err(LifecycleError::NonMonotonicRotation { current_from: t0, at: t0 })
        );
        let t1 = t0 + delta;
        prop_assert_eq!(lineage.rotate(vk1, t1, overlap), Err(LifecycleError::DuplicateKey));

        // Valid rotation to generation 2.
        prop_assert_eq!(lineage.rotate(vk2, t1, overlap), Ok(2));
        prop_assert_eq!(lineage.generations().len(), 2);
        prop_assert_eq!(lineage.current().map(|g| g.generation), Some(2));

        let sig1 = sk1.sign(&msg).to_bytes();
        let sig2 = sk2.sign(&msg).to_bytes();

        // Gen 1 verifies at t0; its window is half-open [t0, t1 + overlap).
        let attr1 = lineage.verify_at(&vk1, &msg, &sig1, t0).expect("gen 1 valid at t0");
        prop_assert_eq!(attr1.generation, 1);
        // Half-open validity (b01 covers(): at < valid_until): gen 1 is
        // invalid at t1 + overlap itself; the last valid instant is one
        // before it (when overlap > 0).
        prop_assert_eq!(
            lineage.verify_at(&vk1, &msg, &sig1, t1.saturating_add(overlap)),
            Err(LifecycleError::KeyNotValidAtTime { generation: 1, at: t1.saturating_add(overlap) })
        );
        if overlap > 0 {
            let attr1_last = lineage
                .verify_at(&vk1, &msg, &sig1, t1.saturating_add(overlap) - 1)
                .expect("gen 1 valid just before overlap end");
            prop_assert_eq!(attr1.fingerprint, attr1_last.fingerprint);
        }

        let past_overlap = t1.saturating_add(overlap).saturating_add(1);
        prop_assert_eq!(
            lineage.verify_at(&vk1, &msg, &sig1, past_overlap),
            Err(LifecycleError::KeyNotValidAtTime { generation: 1, at: past_overlap })
        );

        // Gen 2 fails before t1, verifies at t1, and rejects corrupted signatures.
        prop_assert_eq!(
            lineage.verify_at(&vk2, &msg, &sig2, t1 - 1),
            Err(LifecycleError::KeyNotValidAtTime { generation: 2, at: t1 - 1 })
        );
        let attr2 = lineage.verify_at(&vk2, &msg, &sig2, t1).expect("gen 2 valid at t1");
        prop_assert_eq!(attr2.generation, 2);

        let mut bad_sig = sig2;
        bad_sig[0] ^= 0xFF;
        prop_assert_eq!(lineage.verify_at(&vk2, &msg, &bad_sig, t1), Err(LifecycleError::BadSignature));
    }

    /// Retroactive key revocation flags records admitted strictly before `effective_from`,
    /// quarantines records admitted at or after `effective_from`, blocks new admissions
    /// during the effective interval, and clears quarantine via witness or fresh re-attestation.
    #[test]
    fn prop_b02_revocation_sweep_and_revalidation(
        key_seed in any::<[u8; 32]>(),
        attest_seed in any::<[u8; 32]>(),
        t_before in 10u64..1_000u64,
        gap in 1u64..500u64,
        after_offset in 0u64..500u64,
        payload in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        prop_assume!(key_seed != attest_seed);
        let sk_revoked = SigningKey::from_bytes(&key_seed);
        let vk_revoked = sk_revoked.verifying_key().to_bytes();
        let sk_attest = SigningKey::from_bytes(&attest_seed);
        let vk_attest = sk_attest.verifying_key().to_bytes();
        prop_assume!(vk_revoked != vk_attest);

        let effective_from = t_before + gap;
        let t_under = effective_from + after_offset;
        let recorded_at = t_under + 10;

        let mut reg = RevocationRegistry::new();
        reg.admit(
            "rec-before".to_string(),
            vk_revoked,
            "peer-a".to_string(),
            t_before,
            1,
            None,
            payload.clone(),
        )
        .expect("admit before revocation");
        reg.admit(
            "rec-under".to_string(),
            vk_revoked,
            "peer-a".to_string(),
            t_under,
            1,
            None,
            payload.clone(),
        )
        .expect("admit under revocation window before notice arrived");

        // Inverted bounded interval is rejected.
        let bad_rev = RevocationRecord {
            record_id: "rev-bad".to_string(),
            subject: RevocationSubject::Key(vk_revoked),
            effective_from,
            effective_until: Some(effective_from),
            reason: RevocationReason::KeyCompromise,
            recorded_at,
        };
        prop_assert!(matches!(
            reg.apply_revocation(bad_rev),
            Err(RevocationError::InvertedInterval { .. })
        ), "expected InvertedInterval");

        // Unbounded revocation sweeps both records in admission order.
        let rev = RevocationRecord {
            record_id: "rev-1".to_string(),
            subject: RevocationSubject::Key(vk_revoked),
            effective_from,
            effective_until: None,
            reason: RevocationReason::KeyCompromise,
            recorded_at,
        };
        let affected = reg.apply_revocation(rev).expect("apply valid revocation");
        prop_assert_eq!(affected, vec!["rec-before".to_string(), "rec-under".to_string()]);

        // Future admission under revoked key is denied.
        prop_assert_eq!(
            reg.admission_decision(&vk_revoked, "peer-a", recorded_at),
            Decision::Deny(DenyReason::RevokedKey)
        );
        prop_assert_eq!(
            reg.admit(
                "rec-new".to_string(),
                vk_revoked,
                "peer-a".to_string(),
                recorded_at,
                1,
                None,
                payload.clone(),
            ),
            Err(RevocationError::RevokedKey)
        );

        // Verify Flagged vs Quarantined statuses and historical validity.
        let r_before = reg.find_record("rec-before").expect("rec-before exists");
        prop_assert_eq!(
            r_before.status.clone(),
            RecordStatus::Flagged {
                flagged_at: recorded_at,
                cause: AffectCause::AdmittedBeforeRevocation,
            }
        );
        prop_assert!(r_before.status.is_releasable());
        prop_assert_eq!(r_before.status.historical_validity(), HistoricalValidity::Indeterminate);

        let r_under = reg.find_record("rec-under").expect("rec-under exists");
        prop_assert_eq!(
            r_under.status.clone(),
            RecordStatus::Quarantined {
                quarantined_at: recorded_at,
                cause: AffectCause::AdmittedUnderRevocation,
            }
        );
        prop_assert!(!r_under.status.is_releasable());
        prop_assert_eq!(r_under.status.historical_validity(), HistoricalValidity::Indeterminate);

        // Insufficient witness fails; sufficient witness clears rec-before.
        prop_assert!(matches!(
            reg.revalidate(
                "rec-before",
                &RevalidationEvidence::WitnessedGoodThrough { through: t_before - 1 },
                recorded_at + 1,
            ),
            Err(RevocationError::InsufficientWitness { .. })
        ), "expected InsufficientWitness");
        prop_assert_eq!(
            reg.revalidate(
                "rec-before",
                &RevalidationEvidence::WitnessedGoodThrough { through: t_before },
                recorded_at + 1,
            ),
            Ok(RevalidationMethod::IndependentWitness)
        );
        prop_assert_eq!(
            reg.find_record("rec-before").unwrap().status.historical_validity(),
            HistoricalValidity::Valid
        );

        // Re-attestation under the revoked key fails; under an unrevoked key clears quarantine.
        let sig_revoked = sk_revoked.sign(&payload).to_bytes();
        prop_assert_eq!(
            reg.revalidate(
                "rec-under",
                &RevalidationEvidence::Reattested {
                    key: vk_revoked,
                    signature: sig_revoked,
                },
                recorded_at + 2,
            ),
            Err(RevocationError::AttestingKeyRevoked)
        );

        let sig_good = sk_attest.sign(&payload).to_bytes();
        prop_assert_eq!(
            reg.revalidate(
                "rec-under",
                &RevalidationEvidence::Reattested {
                    key: vk_attest,
                    signature: sig_good,
                },
                recorded_at + 2,
            ),
            Ok(RevalidationMethod::Reattestation)
        );
        let r_cleared = reg.find_record("rec-under").unwrap();
        prop_assert!(r_cleared.status.is_releasable());
        prop_assert_eq!(r_cleared.status.historical_validity(), HistoricalValidity::Valid);
    }

    /// `ReplayGuard` enforces null-ID rejection, freshness bounds, exact replay vs.
    /// binding-conflict classification, monotonic clock regression failure, and
    /// fail-closed capacity saturation.
    #[test]
    fn prop_b03_replay_guard_freshness_replay_conflict_and_capacity(
        id1 in any::<[u8; 32]>(),
        id2 in any::<[u8; 32]>(),
        digest1 in any::<[u8; 32]>(),
        digest2 in any::<[u8; 32]>(),
        now in 1_000u64..100_000u64,
        max_age in 10u64..1_000u64,
        max_future_skew in 0u64..200u64,
    ) {
        prop_assume!(id1 != [0u8; 32] && id2 != [0u8; 32] && id1 != id2);
        prop_assume!(digest1 != digest2);

        let window = FreshnessWindow { max_age, max_future_skew };
        let mut guard = ReplayGuard::new(window, 1);

        // Null event ID is always malformed.
        let null_ev = PresentedEvent {
            event_id: [0u8; 32],
            payload_digest: digest1,
            issued_at: now,
        };
        prop_assert_eq!(
            guard.admit(null_ev, now),
            Err(ReplayError::MalformedEnvelope { event_id: [0u8; 32] })
        );

        // Too far in the future is NotYetValid.
        let future_ev = PresentedEvent {
            event_id: id1,
            payload_digest: digest1,
            issued_at: now + max_future_skew + 1,
        };
        prop_assert!(matches!(
            guard.admit(future_ev, now),
            Err(ReplayError::NotYetValid { .. })
        ), "expected NotYetValid");

        // Too old is Expired.
        let old_ev = PresentedEvent {
            event_id: id1,
            payload_digest: digest1,
            issued_at: now.saturating_sub(max_age).saturating_sub(1),
        };
        prop_assert!(matches!(
            guard.admit(old_ev, now),
            Err(ReplayError::Expired { .. })
        ), "expected Expired");

        // Fresh admission succeeds and fills capacity=1 ledger.
        let ev1 = PresentedEvent {
            event_id: id1,
            payload_digest: digest1,
            issued_at: now,
        };
        let accepted = guard.admit(ev1, now).expect("first fresh admission succeeds");
        prop_assert_eq!(accepted.event_id, id1);
        prop_assert_eq!(accepted.fresh_until, now + max_age);
        prop_assert_eq!(guard.ledger_len(), 1);

        // Identical re-presentation is Replay; changed digest is BindingConflict.
        prop_assert_eq!(
            guard.admit(ev1, now),
            Err(ReplayError::Replay { event_id: id1, first_seen_at: now })
        );
        let conflict_ev = PresentedEvent {
            event_id: id1,
            payload_digest: digest2,
            issued_at: now,
        };
        prop_assert_eq!(
            guard.admit(conflict_ev, now),
            Err(ReplayError::BindingConflict { event_id: id1, first_seen_at: now })
        );

        // Distinct fresh event while at capacity=1 fails closed with LedgerSaturated.
        let ev2 = PresentedEvent {
            event_id: id2,
            payload_digest: digest2,
            issued_at: now,
        };
        prop_assert_eq!(
            guard.admit(ev2, now),
            Err(ReplayError::LedgerSaturated { capacity: 1 })
        );

        // Regressing logical clock fails closed with ClockRegressed.
        prop_assert_eq!(
            guard.admit(ev2, now - 1),
            Err(ReplayError::ClockRegressed { highest_now: now, now: now - 1 })
        );

        // Advancing past ev1's freshness prunes ev1, freeing capacity for ev2,
        // while late re-presentation of ev1 fails as Expired (never re-admitted).
        let later = now + max_age + 1;
        let ev2_later = PresentedEvent {
            event_id: id2,
            payload_digest: digest2,
            issued_at: later,
        };
        prop_assert!(guard.admit(ev2_later, later).is_ok());
        prop_assert_eq!(guard.ledger_len(), 1);
        prop_assert!(matches!(
            guard.admit(ev1, later),
            Err(ReplayError::Expired { .. })
        ), "expected Expired");
    }
}

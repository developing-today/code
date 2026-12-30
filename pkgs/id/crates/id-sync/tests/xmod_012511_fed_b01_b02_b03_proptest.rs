#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Cross-module property-based tests for federation slices `b01_key_lifecycle`,
//! `b02_key_revocation`, and `b03_replay_guard`.

use ed25519_dalek::{Signer as _, SigningKey};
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
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn b01_lineage_rotation_overlap_and_historical_attribution(
        k1_seed in any::<[u8; 32]>(),
        k2_seed in any::<[u8; 32]>(),
        t0 in 10u64..1_000u64,
        rot_delta in 1u64..500u64,
        overlap in 0u64..500u64,
        msg in prop::collection::vec(any::<u8>(), 1..128),
    ) {
        prop_assume!(k1_seed != k2_seed);
        let k1 = SigningKey::from_bytes(&k1_seed);
        let k2 = SigningKey::from_bytes(&k2_seed);
        let vk1 = k1.verifying_key().to_bytes();
        let vk2 = k2.verifying_key().to_bytes();

        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.enroll(vk1, t0).unwrap(), 1);
        prop_assert_eq!(lineage.enroll(vk2, t0), Err(LifecycleError::AlreadyEnrolled));

        let t1 = t0 + rot_delta;
        // Non-monotonic rotation is rejected.
        prop_assert!(matches!(
            lineage.rotate(vk2, t0, overlap),
            Err(LifecycleError::NonMonotonicRotation { .. })
        ), "expected NonMonotonicRotation");
        // Duplicate key rotation is rejected.
        prop_assert_eq!(lineage.rotate(vk1, t1, overlap), Err(LifecycleError::DuplicateKey));

        prop_assert_eq!(lineage.rotate(vk2, t1, overlap).unwrap(), 2);

        let sig1 = k1.sign(&msg).to_bytes();
        let sig2 = k2.sign(&msg).to_bytes();

        // Historical event signed at t0 still attributes to generation 1 after rotation.
        let attr_hist = lineage.verify_at(&vk1, &msg, &sig1, t0).unwrap();
        prop_assert_eq!(attr_hist.generation, 1);

        // Overlap window is half-open [t1, t1 + overlap) for gen 1
        // (b01 covers(): at < valid_until): at t1 + overlap gen 1 is out,
        // gen 2 (valid from t1) verifies.
        prop_assert_eq!(
            lineage.verify_at(&vk1, &msg, &sig1, t1 + overlap),
            Err(LifecycleError::KeyNotValidAtTime { generation: 1, at: t1 + overlap })
        );
        if overlap > 0 {
            let attr_ov1 = lineage.verify_at(&vk1, &msg, &sig1, t1 + overlap - 1).unwrap();
            prop_assert_eq!(attr_ov1.generation, 1);
        }
        let attr_ov2 = lineage.verify_at(&vk2, &msg, &sig2, t1).unwrap();
        prop_assert_eq!(attr_ov2.generation, 2);

        // Past overlap window, gen 1 is rejected while gen 2 remains valid.
        let after = t1 + overlap + 1;
        prop_assert_eq!(
            lineage.verify_at(&vk1, &msg, &sig1, after),
            Err(LifecycleError::KeyNotValidAtTime { generation: 1, at: after })
        );
        prop_assert_eq!(lineage.verify_at(&vk2, &msg, &sig2, after).unwrap().generation, 2);
    }

    #[test]
    fn b01_and_b02_revocation_sweep_and_revalidation_preserves_bytes(
        k1_seed in any::<[u8; 32]>(),
        k2_seed in any::<[u8; 32]>(),
        t_early in 10u64..100u64,
        gap in 5u64..100u64,
        payload in prop::collection::vec(any::<u8>(), 1..128),
    ) {
        prop_assume!(k1_seed != k2_seed);
        let k1 = SigningKey::from_bytes(&k1_seed);
        let k2 = SigningKey::from_bytes(&k2_seed);
        let vk1 = k1.verifying_key().to_bytes();
        let vk2 = k2.verifying_key().to_bytes();

        let t_rev = t_early + gap;
        let t_late = t_rev + 10;

        let mut lineage = KeyLineage::new();
        lineage.enroll(vk1, t_early).unwrap();
        lineage.rotate(vk2, t_rev, 50).unwrap();

        let sig1 = k1.sign(&payload).to_bytes();
        lineage.verify_at(&vk1, &payload, &sig1, t_early).unwrap();

        let mut reg = RevocationRegistry::new();
        reg.admit("rec-early".to_owned(), vk1, "peer-1".to_owned(), t_early, 1, Some(t_early), payload.clone())
            .unwrap();
        reg.admit("rec-late".to_owned(), vk1, "peer-1".to_owned(), t_late, 1, Some(t_late), payload.clone())
            .unwrap();

        let affected = reg
            .apply_revocation(RevocationRecord {
                record_id: "rev-1".to_owned(),
                subject: RevocationSubject::Key(vk1),
                effective_from: t_rev,
                effective_until: None,
                reason: RevocationReason::KeyCompromise,
                recorded_at: t_late + 5,
            })
            .unwrap();
        prop_assert_eq!(affected, vec!["rec-early".to_owned(), "rec-late".to_owned()]);

        // Early record is Flagged; late record is Quarantined.
        let r_early = reg.find_record("rec-early").unwrap();
        prop_assert!(matches!(
            r_early.status,
            RecordStatus::Flagged { cause: AffectCause::AdmittedBeforeRevocation, .. }
        ), "expected AdmittedBeforeRevocation");
        let r_late = reg.find_record("rec-late").unwrap();
        prop_assert!(matches!(
            r_late.status,
            RecordStatus::Quarantined { cause: AffectCause::AdmittedUnderRevocation, .. }
        ), "expected AdmittedUnderRevocation");
        prop_assert!(!r_late.status.is_releasable());

        // New admission under revoked vk1 fails closed.
        prop_assert_eq!(
            reg.admit("rec-blocked".to_owned(), vk1, "peer-1".to_owned(), t_late + 6, 1, None, payload.clone()),
            Err(RevocationError::RevokedKey)
        );
        prop_assert_eq!(
            reg.admission_decision(&vk1, "peer-1", t_late + 6),
            Decision::Deny(DenyReason::RevokedKey)
        );

        // Clear rec-early with an independent witness; clear rec-late by re-attesting under unrevoked vk2.
        let m1 = reg
            .revalidate("rec-early", &RevalidationEvidence::WitnessedGoodThrough { through: t_early }, t_late + 10)
            .unwrap();
        prop_assert_eq!(m1, RevalidationMethod::IndependentWitness);

        let reattest_sig = k2.sign(&payload).to_bytes();
        let m2 = reg
            .revalidate("rec-late", &RevalidationEvidence::Reattested { key: vk2, signature: reattest_sig }, t_late + 10)
            .unwrap();
        prop_assert_eq!(m2, RevalidationMethod::Reattestation);

        // Stored bytes are preserved untouched.
        prop_assert_eq!(&reg.find_record("rec-early").unwrap().signed_bytes, &payload);
        prop_assert_eq!(&reg.find_record("rec-late").unwrap().signed_bytes, &payload);
        prop_assert!(reg.find_record("rec-late").unwrap().status.is_releasable());
    }

    #[test]
    fn b03_replay_guard_freshness_dedup_and_clock_monotonicity(
        ev_id in any::<[u8; 32]>(),
        digest_a in any::<[u8; 32]>(),
        digest_b in any::<[u8; 32]>(),
        now in 1_000u64..100_000u64,
        max_age in 10u64..500u64,
        max_future_skew in 5u64..100u64,
        capacity in 1usize..16usize,
    ) {
        prop_assume!(ev_id != [0u8; 32]);
        prop_assume!(digest_a != digest_b);

        let window = FreshnessWindow { max_age, max_future_skew };
        let mut guard = ReplayGuard::new(window, capacity);

        // Zero event ID is malformed.
        let zero_ev = PresentedEvent { event_id: [0u8; 32], payload_digest: digest_a, issued_at: now };
        prop_assert!(matches!(guard.admit(zero_ev, now), Err(ReplayError::MalformedEnvelope { .. })), "expected MalformedEnvelope");

        // Future-skewed event is NotYetValid.
        let future_ev = PresentedEvent {
            event_id: ev_id,
            payload_digest: digest_a,
            issued_at: now + max_future_skew + 1,
        };
        prop_assert!(matches!(guard.admit(future_ev, now), Err(ReplayError::NotYetValid { .. })), "expected NotYetValid");

        // Expired event is rejected.
        let old_ev = PresentedEvent {
            event_id: ev_id,
            payload_digest: digest_a,
            issued_at: now - max_age - 1,
        };
        prop_assert!(matches!(guard.admit(old_ev, now), Err(ReplayError::Expired { .. })), "expected Expired");

        // Valid fresh event is admitted once.
        let valid_ev = PresentedEvent { event_id: ev_id, payload_digest: digest_a, issued_at: now };
        let accepted = guard.admit(valid_ev, now).unwrap();
        prop_assert_eq!(accepted.event_id, ev_id);
        prop_assert!(guard.ledger_len() <= capacity);

        // Exact replay fails with Replay.
        prop_assert!(matches!(guard.admit(valid_ev, now), Err(ReplayError::Replay { .. })), "expected Replay");

        // Same ID with different binding fails with BindingConflict.
        let conflict_ev = PresentedEvent { event_id: ev_id, payload_digest: digest_b, issued_at: now };
        prop_assert!(matches!(guard.admit(conflict_ev, now), Err(ReplayError::BindingConflict { .. })), "expected BindingConflict");

        // Regressed clock fails closed.
        prop_assert!(matches!(
            guard.admit(valid_ev, now - 1),
            Err(ReplayError::ClockRegressed { .. })
        ), "expected ClockRegressed");
    }

    #[test]
    fn b01_b02_b03_combined_pipeline_at_most_once_and_fail_closed(
        k_seed in any::<[u8; 32]>(),
        ev_id1 in any::<[u8; 32]>(),
        ev_id2 in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..96),
        now in 500u64..50_000u64,
    ) {
        prop_assume!(ev_id1 != [0u8; 32] && ev_id2 != [0u8; 32] && ev_id1 != ev_id2);
        let key = SigningKey::from_bytes(&k_seed);
        let vk = key.verifying_key().to_bytes();
        let sig = key.sign(&payload).to_bytes();
        let digest = *blake3::hash(&payload).as_bytes();

        let mut lineage = KeyLineage::new();
        lineage.enroll(vk, now - 10).unwrap();
        let mut rev_reg = RevocationRegistry::new();
        let mut guard = ReplayGuard::new(FreshnessWindow { max_age: 60, max_future_skew: 10 }, 8);

        // Step 1: verify lineage, check revocation, admit to replay guard.
        prop_assert_eq!(lineage.verify_at(&vk, &payload, &sig, now).unwrap().generation, 1);
        prop_assert_eq!(rev_reg.admission_decision(&vk, "peer-a", now), Decision::Allow);
        let ev1 = PresentedEvent { event_id: ev_id1, payload_digest: digest, issued_at: now };
        guard.admit(ev1, now).unwrap();
        prop_assert!(matches!(guard.admit(ev1, now), Err(ReplayError::Replay { .. })), "expected Replay");

        // Step 2: revoke key; next distinct event from same signer is blocked at revocation gate.
        rev_reg
            .apply_revocation(RevocationRecord {
                record_id: "rev-pipe".to_owned(),
                subject: RevocationSubject::Key(vk),
                effective_from: now,
                effective_until: None,
                reason: RevocationReason::KeyCompromise,
                recorded_at: now + 1,
            })
            .unwrap();
        prop_assert_eq!(
            rev_reg.admission_decision(&vk, "peer-a", now + 1),
            Decision::Deny(DenyReason::RevokedKey)
        );
    }
}

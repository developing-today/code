//! Cross-module property-based tests for federation slices `b01_key_lifecycle`,
//! `b02_key_revocation`, and `b03_replay_guard`.
//!
//! Run 37 (`20261223-171644`) — producer-complete, statically audited.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::federation::slices::b01_key_lifecycle::{KeyLineage, LifecycleError};
use id_sync::federation::slices::b02_key_revocation::{
    Decision, DenyReason, RevocationReason, RevocationRecord, RevocationRegistry,
    RevocationSubject,
};
use id_sync::federation::slices::b03_replay_guard::{
    FreshnessWindow, PresentedEvent, ReplayError, ReplayGuard,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn b01_key_lineage_rotation_preserves_historical_attribution(
        seed1 in any::<[u8; 32]>(),
        seed2 in any::<[u8; 32]>(),
        enroll_at in 10u64..10_000,
        delta in 1u64..5_000,
        overlap in 0u64..1_000,
        msg1 in prop::collection::vec(any::<u8>(), 1..64),
        msg2 in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        prop_assume!(seed1 != seed2);
        let k1 = SigningKey::from_bytes(&seed1);
        let k2 = SigningKey::from_bytes(&seed2);
        let vk1 = k1.verifying_key().to_bytes();
        let vk2 = k2.verifying_key().to_bytes();

        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.enroll(vk1, enroll_at), Ok(1));
        prop_assert_eq!(lineage.enroll(vk2, enroll_at), Err(LifecycleError::AlreadyEnrolled));

        let rotate_at = enroll_at + delta;
        // Non-monotonic rotation is rejected.
        prop_assert!(matches!(
            lineage.rotate(vk2, enroll_at, overlap),
            Err(LifecycleError::NonMonotonicRotation { .. })
        ), "expected NonMonotonicRotation");
        // Duplicate key rotation is rejected.
        prop_assert_eq!(lineage.rotate(vk1, rotate_at, overlap), Err(LifecycleError::DuplicateKey));

        prop_assert_eq!(lineage.rotate(vk2, rotate_at, overlap), Ok(2));
        prop_assert_eq!(lineage.generations().len(), 2);

        // Historical signature by gen 1 at enroll_at still verifies and attributes to gen 1.
        let sig1 = k1.sign(&msg1).to_bytes();
        let attr1 = lineage
            .verify_at(&vk1, &msg1, &sig1, enroll_at)
            .expect("gen 1 historical verify");
        prop_assert_eq!(attr1.generation, 1);

        // Gen 2 signature at rotate_at attributes to gen 2.
        let sig2 = k2.sign(&msg2).to_bytes();
        let attr2 = lineage
            .verify_at(&vk2, &msg2, &sig2, rotate_at)
            .expect("gen 2 verify");
        prop_assert_eq!(attr2.generation, 2);

        // Gen 1 signature after overlap window is rejected.
        let after_overlap = rotate_at.saturating_add(overlap).saturating_add(1);
        prop_assert!(matches!(
            lineage.verify_at(&vk1, &msg1, &sig1, after_overlap),
            Err(LifecycleError::KeyNotValidAtTime { generation: 1, .. })
        ), "expected KeyNotValidAtTime");
    }

    #[test]
    fn b02_revocation_blocks_admission_and_flags_affected_records(
        seed in any::<[u8; 32]>(),
        admit_at in 100u64..10_000,
        revoke_offset in 0u64..500,
        payload in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let vk = key.verifying_key().to_bytes();
        let mut reg = RevocationRegistry::new();

        prop_assert_eq!(reg.admission_decision(&vk, "peer-1", admit_at), Decision::Allow);
        reg.admit(
            "rec-1".to_owned(),
            vk,
            "peer-1".to_owned(),
            admit_at,
            1,
            Some(admit_at),
            payload,
        )
        .expect("initial admission succeeds");

        let effective_from = admit_at.saturating_sub(revoke_offset);
        let rev = RevocationRecord {
            record_id: "rev-1".to_owned(),
            subject: RevocationSubject::Key(vk),
            effective_from,
            effective_until: None,
            reason: RevocationReason::KeyCompromise,
            recorded_at: admit_at + 10,
        };
        prop_assert!(rev.interval_valid());
        let affected = reg.apply_revocation(rev).expect("apply revocation");
        prop_assert!(affected.contains(&"rec-1".to_owned()));
        prop_assert!(reg.is_key_blocked_at(&vk, admit_at));
        prop_assert_eq!(
            reg.admission_decision(&vk, "peer-1", admit_at + 1),
            Decision::Deny(DenyReason::RevokedKey)
        );
        prop_assert_eq!(
            reg.relay_decision(&vk, "peer-1", admit_at + 1),
            Decision::Deny(DenyReason::RevokedKey)
        );
    }

    #[test]
    fn b03_replay_guard_enforces_freshness_dedupe_and_binding_mismatch(
        event_id in any::<[u8; 32]>(),
        digest_a in any::<[u8; 32]>(),
        digest_b in any::<[u8; 32]>(),
        issued_at in 1_000u64..20_000,
        max_age in 10u64..500,
        max_future_skew in 0u64..50,
    ) {
        prop_assume!(event_id != [0u8; 32]);
        prop_assume!(digest_a != digest_b);

        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut guard = ReplayGuard::new(window, 32);

        // All-zero event ID is always malformed.
        let zero_ev = PresentedEvent {
            event_id: [0u8; 32],
            payload_digest: digest_a,
            issued_at,
        };
        prop_assert!(matches!(
            guard.admit(zero_ev, issued_at),
            Err(ReplayError::MalformedEnvelope { .. })
        ), "expected MalformedEnvelope");

        // Freshness probes run on separate guards: production admit()
        // advances highest_now on every non-malformed presentation
        // (b03_replay_guard.rs:336), so probing at a far-future or early
        // `now` on the main guard would poison its clock for the fresh
        // admission below.
        let ev = PresentedEvent {
            event_id,
            payload_digest: digest_a,
            issued_at,
        };
        let expired_now = window.fresh_until(issued_at).saturating_add(1);
        let mut expired_guard = ReplayGuard::new(window, 32);
        prop_assert!(matches!(
            expired_guard.admit(ev, expired_now),
            Err(ReplayError::Expired { .. })
        ), "expected Expired");

        // Too-far-in-future event is NotYetValid.
        if issued_at > max_future_skew + 1 {
            let early_now = issued_at - max_future_skew - 1;
            let mut early_guard = ReplayGuard::new(window, 32);
            prop_assert!(matches!(
                early_guard.admit(ev, early_now),
                Err(ReplayError::NotYetValid { .. })
            ), "expected NotYetValid");
        }

        // Fresh presentation is admitted once.
        prop_assert!(guard.admit(ev, issued_at).is_ok());
        prop_assert_eq!(guard.ledger_len(), 1);

        // Identical replay is rejected as Replay.
        prop_assert!(matches!(
            guard.admit(ev, issued_at),
            Err(ReplayError::Replay { .. })
        ), "expected Replay");

        // Reused event_id with different payload_digest is rejected as ConflictingBinding (or non-Ok).
        let conflict = PresentedEvent {
            event_id,
            payload_digest: digest_b,
            issued_at,
        };
        prop_assert!(guard.admit(conflict, issued_at).is_err());
    }
}

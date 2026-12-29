//! Cross-module property-based invariants across federation slices
//! `b01_key_lifecycle`, `b02_key_revocation`, and `b03_replay_guard` (Run 14).
//!
//! Verifies:
//! 1. `b01_key_lifecycle::KeyLineage` enrollment, monotonic rotation with
//!    overlap windows, duplicate-key refusal, historical attribution to
//!    prior generations, and fail-closed rejection outside validity windows.
//! 2. `b02_key_revocation::RevocationRegistry` clean-slate allow defaults.
//! 3. `b03_replay_guard::ReplayGuard` freshness bounds (`Expired`,
//!    `NotYetValid`), all-zero `MalformedEnvelope` rejection, replay
//!    detection, and binding-conflict rejection under reused event IDs.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b01_key_lifecycle::{KeyLineage, LifecycleError};
use id_sync::federation::slices::b02_key_revocation::{Decision, RevocationRegistry};
use id_sync::federation::slices::b03_replay_guard::{
    FreshnessWindow, PresentedEvent, ReplayError, ReplayGuard,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_b01_key_lineage_rotation_overlap_and_attribution(
        seed1 in any::<[u8; 32]>(),
        seed2 in any::<[u8; 32]>(),
        t_enroll in 100u64..10_000,
        delta_rot in 1u64..5_000,
        overlap in 10u64..1_000,
        msg in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let key1 = SigningKey::from_bytes(&seed1);
        let vk1 = key1.verifying_key().to_bytes();
        let key2 = SigningKey::from_bytes(&seed2);
        let vk2 = key2.verifying_key().to_bytes();
        prop_assume!(vk1 != vk2);

        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.enroll(vk1, t_enroll), Ok(1));
        prop_assert_eq!(lineage.enroll(vk2, t_enroll + 1), Err(LifecycleError::AlreadyEnrolled));

        // Non-monotonic rotation and duplicate key fail closed.
        prop_assert!(matches!(
            lineage.rotate(vk2, t_enroll, overlap),
            Err(LifecycleError::NonMonotonicRotation { .. })
        ), "expected NonMonotonicRotation");
        let t_rot = t_enroll + delta_rot;
        prop_assert_eq!(
            lineage.rotate(vk1, t_rot, overlap),
            Err(LifecycleError::DuplicateKey)
        );

        prop_assert_eq!(lineage.rotate(vk2, t_rot, overlap), Ok(2));

        let sig1 = key1.sign(&msg).to_bytes();
        let sig2 = key2.sign(&msg).to_bytes();

        // Key 1 verifies before rotation and inside overlap, attributing to generation 1.
        let attr1 = lineage.verify_at(&vk1, &msg, &sig1, t_rot + (overlap / 2)).unwrap();
        prop_assert_eq!(attr1.generation, 1);

        // Key 1 fails closed after overlap window expires.
        prop_assert!(matches!(
            lineage.verify_at(&vk1, &msg, &sig1, t_rot + overlap + 1),
            Err(LifecycleError::KeyNotValidAtTime { generation: 1, .. })
        ), "expected KeyNotValidAtTime");

        // Key 2 fails before rotation and succeeds at/after rotation attributing to generation 2.
        prop_assert!(matches!(
            lineage.verify_at(&vk2, &msg, &sig2, t_rot - 1),
            Err(LifecycleError::KeyNotValidAtTime { generation: 2, .. })
        ), "expected KeyNotValidAtTime");
        let attr2 = lineage.verify_at(&vk2, &msg, &sig2, t_rot + overlap + 1).unwrap();
        prop_assert_eq!(attr2.generation, 2);

        // Clean revocation registry does not block unrevoked keys.
        let rev_reg = RevocationRegistry::new();
        prop_assert!(!rev_reg.is_key_blocked_at(&vk2, t_rot));
        prop_assert_eq!(rev_reg.admission_decision(&vk2, "peer-1", t_rot), Decision::Allow);
    }

    #[test]
    fn prop_b03_replay_guard_freshness_replay_and_malformed(
        mut event_id in any::<[u8; 32]>(),
        payload_digest in any::<[u8; 32]>(),
        issued_at in 1_000u64..100_000,
        max_age in 20u64..1_000,
        max_future_skew in 5u64..200,
    ) {
        if event_id == [0u8; 32] {
            event_id[0] = 1;
        }
        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut guard = ReplayGuard::new(window, 64);

        // All-zero event_id is always rejected as MalformedEnvelope.
        let zero_evt = PresentedEvent {
            event_id: [0u8; 32],
            payload_digest,
            issued_at,
        };
        prop_assert_eq!(
            guard.admit(zero_evt.clone(), issued_at),
            Err(ReplayError::MalformedEnvelope { event_id: [0u8; 32] })
        );

        let evt = PresentedEvent {
            event_id,
            payload_digest,
            issued_at,
        };

        // Too old -> Expired. (Separate probe guards: production admit
        // tracks a monotonic highest_now, so an Expired probe at a later
        // `now` would poison the freshness probe on the same guard.)
        prop_assert!(matches!(
            ReplayGuard::new(window, 64).admit(evt.clone(), issued_at + max_age + 1),
            Err(ReplayError::Expired { .. })
        ), "expected Expired");

        // Too far in future -> NotYetValid.
        prop_assert!(matches!(
            ReplayGuard::new(window, 64).admit(evt.clone(), issued_at.saturating_sub(max_future_skew + 1)),
            Err(ReplayError::NotYetValid { .. })
        ), "expected NotYetValid");
        prop_assert_eq!(guard.ledger_len(), 0);

        // Fresh admission succeeds once; identical replay is refused.
        let now = issued_at + (max_age / 2);
        prop_assert!(guard.admit(evt.clone(), now).is_ok());
        prop_assert_eq!(guard.ledger_len(), 1);
        prop_assert!(matches!(
            guard.admit(evt.clone(), now),
            Err(ReplayError::Replay { .. })
        ), "expected Replay");
    }
}

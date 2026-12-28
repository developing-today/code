//! Property-based tests for `b01_key_lifecycle` enrollment, monotonic rotation,
//! overlap windows, historical verification, and snapshot invariants (`Refs #10183`).

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b01_key_lifecycle::{KeyLineage, LifecycleError};
use proptest::prelude::*;

fn arb_seed() -> impl Strategy<Value = [u8; 32]> {
    any::<[u8; 32]>()
}

proptest! {
    #[test]
    fn prop_enroll_and_not_enrolled_error_paths(
        seed_a in arb_seed(),
        seed_b in arb_seed(),
        at in 0u64..=100_000u64,
    ) {
        let vk_a = SigningKey::from_bytes(&seed_a).verifying_key().to_bytes();
        let vk_b = SigningKey::from_bytes(&seed_b).verifying_key().to_bytes();

        let mut lineage = KeyLineage::new();
        prop_assert!(lineage.is_empty());
        prop_assert_eq!(lineage.len(), 0);
        prop_assert!(lineage.current().is_none());
        prop_assert_eq!(
            lineage.rotate(vk_a, at, 10),
            Err(LifecycleError::NotEnrolled)
        );

        prop_assert_eq!(lineage.enroll(vk_a, at), Ok(1));
        prop_assert!(!lineage.is_empty());
        prop_assert_eq!(lineage.len(), 1);
        prop_assert_eq!(
            lineage.enroll(vk_b, at.saturating_add(1)),
            Err(LifecycleError::AlreadyEnrolled)
        );
    }

    #[test]
    fn prop_rotate_rejects_non_monotonic_and_duplicate_keys(
        seed_a in arb_seed(),
        seed_b in arb_seed(),
        enroll_at in 10u64..=100_000u64,
        back_delta in 0u64..=10u64,
        overlap in 0u64..=1_000u64,
    ) {
        let vk_a = SigningKey::from_bytes(&seed_a).verifying_key().to_bytes();
        let vk_b = SigningKey::from_bytes(&seed_b).verifying_key().to_bytes();
        prop_assume!(vk_a != vk_b);

        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.enroll(vk_a, enroll_at), Ok(1));

        let non_mono_at = enroll_at.saturating_sub(back_delta);
        prop_assert_eq!(
            lineage.rotate(vk_b, non_mono_at, overlap),
            Err(LifecycleError::NonMonotonicRotation {
                current_from: enroll_at,
                at: non_mono_at,
            })
        );

        prop_assert_eq!(
            lineage.rotate(vk_a, enroll_at.saturating_add(1), overlap),
            Err(LifecycleError::DuplicateKey)
        );
    }

    #[test]
    fn prop_rotation_preserves_history_and_enforces_overlap_boundaries(
        seed_a in arb_seed(),
        seed_b in arb_seed(),
        msg_a in prop::collection::vec(any::<u8>(), 0..=64),
        msg_b in prop::collection::vec(any::<u8>(), 0..=64),
        enroll_at in 1u64..=10_000u64,
        rot_delta in 1u64..=10_000u64,
        overlap in 0u64..=10_000u64,
    ) {
        let sk_a = SigningKey::from_bytes(&seed_a);
        let sk_b = SigningKey::from_bytes(&seed_b);
        let vk_a = sk_a.verifying_key().to_bytes();
        let vk_b = sk_b.verifying_key().to_bytes();
        prop_assume!(vk_a != vk_b);

        let rot_at = enroll_at.saturating_add(rot_delta);
        let overlap_end = rot_at.saturating_add(overlap);

        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.enroll(vk_a, enroll_at), Ok(1));
        prop_assert_eq!(lineage.rotate(vk_b, rot_at, overlap), Ok(2));

        let sig_a = sk_a.sign(&msg_a).to_bytes();
        let sig_b = sk_b.sign(&msg_b).to_bytes();

        // Gen 1 remains valid at enroll_at and at the last covered
        // instant of its half-open overlap window [enroll_at, overlap_end).
        let Ok(attr_start) = lineage.verify_at(&vk_a, &msg_a, &sig_a, enroll_at) else {
            prop_assert!(false, "gen 1 must verify at enroll_at");
            unreachable!();
        };
        prop_assert_eq!(attr_start.generation, 1);

        let Ok(attr_end) = lineage.verify_at(&vk_a, &msg_a, &sig_a, overlap_end - 1) else {
            prop_assert!(false, "gen 1 must verify at overlap_end - 1");
            unreachable!();
        };
        prop_assert_eq!(attr_end.generation, 1);

        // Gen 1 fails strictly before enroll_at and from overlap_end on.
        prop_assert_eq!(
            lineage.verify_at(&vk_a, &msg_a, &sig_a, enroll_at - 1),
            Err(LifecycleError::KeyNotValidAtTime {
                generation: 1,
                at: enroll_at - 1,
            })
        );
        prop_assert_eq!(
            lineage.verify_at(&vk_a, &msg_a, &sig_a, overlap_end),
            Err(LifecycleError::KeyNotValidAtTime {
                generation: 1,
                at: overlap_end,
            })
        );
        prop_assert_eq!(
            lineage.verify_at(&vk_a, &msg_a, &sig_a, overlap_end.saturating_add(1)),
            Err(LifecycleError::KeyNotValidAtTime {
                generation: 1,
                at: overlap_end.saturating_add(1),
            })
        );

        // Gen 2 fails before rot_at and succeeds at rot_at and after overlap_end.
        prop_assert_eq!(
            lineage.verify_at(&vk_b, &msg_b, &sig_b, rot_at - 1),
            Err(LifecycleError::KeyNotValidAtTime {
                generation: 2,
                at: rot_at - 1,
            })
        );
        let Ok(attr_b) = lineage.verify_at(&vk_b, &msg_b, &sig_b, overlap_end.saturating_add(1)) else {
            prop_assert!(false, "gen 2 must verify after overlap_end");
            unreachable!();
        };
        prop_assert_eq!(attr_b.generation, 2);

        // Active generations at rot_at: gen 2, plus gen 1 while its
        // overlap window is open (overlap > 0).
        let active = lineage.active_generations_at(rot_at);
        let snap = lineage.snapshot_at(rot_at);
        prop_assert_eq!(snap.total_generations, 2);
        prop_assert_eq!(snap.current_generation, Some(2));
        if overlap > 0 {
            prop_assert_eq!(active, vec![1, 2]);
            prop_assert_eq!(snap.active_at_count, 2);
        } else {
            prop_assert_eq!(active, vec![2]);
            prop_assert_eq!(snap.active_at_count, 1);
        }
    }

    #[test]
    fn prop_unknown_key_and_tampered_signature_fail_closed(
        seed_a in arb_seed(),
        seed_unknown in arb_seed(),
        msg in prop::collection::vec(any::<u8>(), 1..=64),
        flip_idx in 0usize..64usize,
        flip_mask in 1u8..=255u8,
        at in 0u64..=10_000u64,
    ) {
        let sk_a = SigningKey::from_bytes(&seed_a);
        let vk_a = sk_a.verifying_key().to_bytes();
        let vk_unknown = SigningKey::from_bytes(&seed_unknown).verifying_key().to_bytes();
        prop_assume!(vk_a != vk_unknown);

        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.enroll(vk_a, at), Ok(1));

        let mut sig = sk_a.sign(&msg).to_bytes();
        prop_assert_eq!(
            lineage.verify_at(&vk_unknown, &msg, &sig, at),
            Err(LifecycleError::UnknownKey)
        );

        sig[flip_idx] ^= flip_mask;
        prop_assert_eq!(
            lineage.verify_at(&vk_a, &msg, &sig, at),
            Err(LifecycleError::BadSignature)
        );
    }
}

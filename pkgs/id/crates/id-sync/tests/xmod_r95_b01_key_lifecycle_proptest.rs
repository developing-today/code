//! Property-based tests for `id_sync::federation::slices::b01_key_lifecycle`
//! (`KeyLineage` enrollment, monotonic rotation linkage, overlap-window dual
//! signing, historical signature preservation after rotations, and boundary
//! error rejection).

use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::federation::slices::b01_key_lifecycle::{KeyLineage, LifecycleError};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn lineage_rotation_preserves_history_and_enforces_overlap_boundaries(
        seed1 in any::<[u8; 32]>(),
        seed2 in any::<[u8; 32]>(),
        seed3 in any::<[u8; 32]>(),
        t0 in 10_u64..=10_000_u64,
        dt1 in 1_u64..=1_000_u64,
        overlap1 in 1_u64..=500_u64,
        dt2 in 1_u64..=1_000_u64,
        overlap2 in 1_u64..=500_u64,
        msg in prop::collection::vec(any::<u8>(), 1..=64),
    ) {
        let sk1 = SigningKey::from_bytes(&seed1);
        let sk2 = SigningKey::from_bytes(&seed2);
        let sk3 = SigningKey::from_bytes(&seed3);
        let vk1 = sk1.verifying_key().to_bytes();
        let vk2 = sk2.verifying_key().to_bytes();
        let vk3 = sk3.verifying_key().to_bytes();
        prop_assume!(vk1 != vk2 && vk2 != vk3 && vk1 != vk3);

        let mut lineage = KeyLineage::new();
        prop_assert!(lineage.is_empty());
        // Cannot rotate before enrollment.
        prop_assert_eq!(lineage.rotate(vk1, t0, 10), Err(LifecycleError::NotEnrolled));

        let g1 = lineage.enroll(vk1, t0);
        prop_assert_eq!(g1, Ok(1));
        // Double enroll must fail.
        prop_assert_eq!(lineage.enroll(vk2, t0 + 1), Err(LifecycleError::AlreadyEnrolled));

        let t1 = t0.saturating_add(dt1);
        // Non-monotonic rotation (at <= t0) must fail.
        prop_assert!(matches!(
            lineage.rotate(vk2, t0, overlap1),
            Err(LifecycleError::NonMonotonicRotation { .. })
        ), "expected NonMonotonicRotation for non-monotonic rotate");
        // Duplicate key rotation must fail.
        prop_assert_eq!(lineage.rotate(vk1, t1, overlap1), Err(LifecycleError::DuplicateKey));

        let g2 = lineage.rotate(vk2, t1, overlap1);
        prop_assert_eq!(g2, Ok(2));

        let t2 = t1.saturating_add(dt2);
        let g3 = lineage.rotate(vk3, t2, overlap2);
        prop_assert_eq!(g3, Ok(3));
        prop_assert_eq!(lineage.len(), 3);

        // Linkage integrity across generations.
        if let (Some(gen1), Some(gen2), Some(gen3)) = (
            lineage.generation(1),
            lineage.generation(2),
            lineage.generation(3),
        ) {
            prop_assert_eq!(gen1.supersedes, None);
            prop_assert_eq!(gen1.superseded_by, Some(2));
            prop_assert_eq!(gen2.supersedes, Some(1));
            prop_assert_eq!(gen2.superseded_by, Some(3));
            prop_assert_eq!(gen3.supersedes, Some(2));
            prop_assert_eq!(gen3.superseded_by, None);
            prop_assert!(gen3.is_current());
            prop_assert!(!gen1.is_current());
            prop_assert_eq!(gen1.remaining_validity_at(t1), Some(overlap1));
            prop_assert_eq!(gen1.remaining_validity_at(t1.saturating_add(overlap1)), Some(0));
            prop_assert!(gen1.is_expired_at(t1.saturating_add(overlap1)));
        } else {
            prop_assert!(false, "expected generations 1..=3");
        }

        // Historical signature by gen 1 at t0 still verifies after rotations to gen 3.
        let sig1 = sk1.sign(&msg).to_bytes();
        let attr1 = lineage.verify_at(&vk1, &msg, &sig1, t0);
        prop_assert!(attr1.is_ok());
        if let Ok(a) = attr1 {
            prop_assert_eq!(a.generation, 1);
            prop_assert_eq!(a.fingerprint.len(), 64);
        }

        // During gen 1's overlap window [t1, t1 + overlap1), BOTH gen 1 and gen 2 verify.
        let sig2 = sk2.sign(&msg).to_bytes();
        prop_assert!(lineage.verify_at(&vk1, &msg, &sig1, t1).is_ok());
        prop_assert!(lineage.verify_at(&vk2, &msg, &sig2, t1).is_ok());

        // At exclusive boundary t1 + overlap1, gen 1 is expired and rejected.
        let gen1_end = t1.saturating_add(overlap1);
        prop_assert_eq!(
            lineage.verify_at(&vk1, &msg, &sig1, gen1_end),
            Err(LifecycleError::KeyNotValidAtTime {
                generation: 1,
                at: gen1_end,
            })
        );

        // Before enrollment (t0 - 1), gen 1 is not yet valid.
        prop_assert_eq!(
            lineage.verify_at(&vk1, &msg, &sig1, t0 - 1),
            Err(LifecycleError::KeyNotValidAtTime {
                generation: 1,
                at: t0 - 1,
            })
        );
    }

    #[test]
    fn verify_at_rejects_unknown_key_and_tampered_signature(
        seed_enrolled in any::<[u8; 32]>(),
        seed_unknown in any::<[u8; 32]>(),
        t0 in 1_u64..=10_000_u64,
        msg in prop::collection::vec(any::<u8>(), 1..=64),
        byte_idx in 0_usize..64_usize,
        bit_idx in 0_u8..8_u8,
    ) {
        let sk_enrolled = SigningKey::from_bytes(&seed_enrolled);
        let sk_unknown = SigningKey::from_bytes(&seed_unknown);
        let vk_enrolled = sk_enrolled.verifying_key().to_bytes();
        let vk_unknown = sk_unknown.verifying_key().to_bytes();
        prop_assume!(vk_enrolled != vk_unknown);

        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.enroll(vk_enrolled, t0), Ok(1));

        let sig_unknown = sk_unknown.sign(&msg).to_bytes();
        prop_assert_eq!(
            lineage.verify_at(&vk_unknown, &msg, &sig_unknown, t0),
            Err(LifecycleError::UnknownKey)
        );

        let mut bad_sig = sk_enrolled.sign(&msg).to_bytes();
        bad_sig[byte_idx] ^= 1_u8 << bit_idx;
        prop_assert_eq!(
            lineage.verify_at(&vk_enrolled, &msg, &bad_sig, t0),
            Err(LifecycleError::BadSignature)
        );
    }
}

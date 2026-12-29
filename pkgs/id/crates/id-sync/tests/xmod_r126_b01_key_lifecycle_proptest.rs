//! Property-based tests for `federation::slices::b01_key_lifecycle`
//! (Refs #10183, #4406).

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b01_key_lifecycle::{KeyLineage, LifecycleError};
use proptest::prelude::*;

proptest! {
    #[test]
    fn prop_enroll_rotate_error_paths_and_chain_invariants(
        k1 in any::<[u8; 32]>(),
        k2 in any::<[u8; 32]>(),
        k3 in any::<[u8; 32]>(),
        t0 in 10u64..10_000,
        d1 in 1u64..1_000,
        d2 in 1u64..1_000,
        overlap in 0u64..500,
    ) {
        prop_assume!(k1 != k2 && k2 != k3 && k1 != k3);

        let mut lineage = KeyLineage::new();
        prop_assert!(lineage.is_empty());
        prop_assert_eq!(lineage.rotate(k1, t0, overlap), Err(LifecycleError::NotEnrolled));

        // Enroll generation 1; double enroll rejected.
        prop_assert_eq!(lineage.enroll(k1, t0), Ok(1));
        prop_assert_eq!(lineage.enroll(k2, t0 + 1), Err(LifecycleError::AlreadyEnrolled));

        // Non-monotonic rotation and duplicate key rejected.
        prop_assert_eq!(
            lineage.rotate(k2, t0, overlap),
            Err(LifecycleError::NonMonotonicRotation {
                current_from: t0,
                at: t0,
            })
        );
        prop_assert_eq!(
            lineage.rotate(k1, t0 + d1, overlap),
            Err(LifecycleError::DuplicateKey)
        );

        let t1 = t0 + d1;
        let t2 = t1 + d2;
        prop_assert_eq!(lineage.rotate(k2, t1, overlap), Ok(2));
        prop_assert_eq!(lineage.rotate(k3, t2, overlap), Ok(3));
        prop_assert_eq!(lineage.len(), 3);
        prop_assert!(lineage.generation(0).is_none());
        prop_assert!(lineage.generation(4).is_none());

        for (idx, record) in lineage.generations().iter().enumerate() {
            let num = (idx + 1) as u64;
            prop_assert_eq!(record.generation, num);
            prop_assert_eq!(record.supersedes, if num == 1 { None } else { Some(num - 1) });
            prop_assert_eq!(record.superseded_by, if num == 3 { None } else { Some(num + 1) });
            prop_assert_eq!(record.is_current(), num == 3);
            prop_assert_eq!(record.remaining_validity_at(t2).is_none(), num == 3);
        }
    }

    #[test]
    fn prop_rotation_preserves_historical_verification_and_overlap_bounds(
        seed1 in any::<[u8; 32]>(),
        seed2 in any::<[u8; 32]>(),
        unknown_seed in any::<[u8; 32]>(),
        msg in prop::collection::vec(any::<u8>(), 0..=128),
        t0 in 10u64..10_000,
        d1 in 1u64..1_000,
        overlap in 1u64..500,
        flip_idx in 0usize..64,
        flip_mask in 1u8..=u8::MAX,
    ) {
        prop_assume!(seed1 != seed2 && seed1 != unknown_seed && seed2 != unknown_seed);

        let sk1 = SigningKey::from_bytes(&seed1);
        let pk1 = sk1.verifying_key().to_bytes();
        let sk2 = SigningKey::from_bytes(&seed2);
        let pk2 = sk2.verifying_key().to_bytes();
        let sk_u = SigningKey::from_bytes(&unknown_seed);
        let pk_u = sk_u.verifying_key().to_bytes();

        let t1 = t0 + d1;
        let end1 = t1 + overlap;

        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.enroll(pk1, t0), Ok(1));
        prop_assert_eq!(lineage.rotate(pk2, t1, overlap), Ok(2));

        let sig1 = sk1.sign(&msg).to_bytes();
        let sig2 = sk2.sign(&msg).to_bytes();
        let sig_u = sk_u.sign(&msg).to_bytes();

        // Unknown key fails closed.
        prop_assert_eq!(
            lineage.verify_at(&pk_u, &msg, &sig_u, t1),
            Err(LifecycleError::UnknownKey)
        );

        // Historical event signed at t0 under gen 1 still verifies after rotation.
        let Ok(attr1) = lineage.verify_at(&pk1, &msg, &sig1, t0) else {
            return Err(TestCaseError::fail("expected gen 1 historical verification"));
        };
        prop_assert_eq!(attr1.generation, 1);
        prop_assert_eq!(attr1.fingerprint.len(), 64);

        // During overlap [t1, end1), both gen 1 and gen 2 verify.
        prop_assert!(lineage.verify_at(&pk1, &msg, &sig1, t1).is_ok());
        let Ok(attr2) = lineage.verify_at(&pk2, &msg, &sig2, t1) else {
            return Err(TestCaseError::fail("expected gen 2 verification"));
        };
        prop_assert_eq!(attr2.generation, 2);
        prop_assert_eq!(lineage.active_generations_at(t1), vec![1, 2]);
        let snap = lineage.snapshot_at(t1);
        prop_assert!(snap.in_overlap_window);
        prop_assert_eq!(snap.overlapping_count, 1);
        prop_assert_eq!(snap.next_expiry, Some(end1));

        // At end1, gen 1 is expired while gen 2 remains active.
        prop_assert_eq!(
            lineage.verify_at(&pk1, &msg, &sig1, end1),
            Err(LifecycleError::KeyNotValidAtTime {
                generation: 1,
                at: end1,
            })
        );
        prop_assert!(lineage.verify_at(&pk2, &msg, &sig2, end1).is_ok());

        // Flipped signature byte fails with BadSignature.
        let mut bad_sig = sig2;
        bad_sig[flip_idx] ^= flip_mask;
        prop_assert_eq!(
            lineage.verify_at(&pk2, &msg, &bad_sig, t1),
            Err(LifecycleError::BadSignature)
        );
    }

    #[test]
    fn prop_snapshot_counts_consistent_across_time(
        k1 in any::<[u8; 32]>(),
        k2 in any::<[u8; 32]>(),
        k3 in any::<[u8; 32]>(),
        query_at in 0u64..1_000,
    ) {
        prop_assume!(k1 != k2 && k2 != k3 && k1 != k3);

        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.enroll(k1, 100), Ok(1));
        prop_assert_eq!(lineage.rotate(k2, 200, 100), Ok(2));
        prop_assert_eq!(lineage.rotate(k3, 400, 50), Ok(3));

        let active = lineage.active_generations_at(query_at);
        let snap = lineage.snapshot_at(query_at);
        prop_assert_eq!(snap.total_generations, 3);
        prop_assert_eq!(snap.current_generation, Some(3));
        prop_assert_eq!(snap.active_at_count, active.len());
        prop_assert!(snap.overlapping_count <= snap.active_at_count);
        prop_assert_eq!(snap.in_overlap_window, snap.overlapping_count > 0);
    }
}

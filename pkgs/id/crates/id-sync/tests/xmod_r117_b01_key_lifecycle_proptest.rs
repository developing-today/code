//! Property-based tests for `id_sync::federation::slices::b01_key_lifecycle`.
//!
//! Covers enrollment/rotation error invariants, generation chain linkage,
//! historical attribution across rotations, half-open overlap window
//! boundaries, and point-in-time `KeyLineageSnapshot` telemetry.

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b01_key_lifecycle::{KeyLineage, LifecycleError};
use proptest::prelude::*;

fn arb_seed() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn enroll_rotate_and_lineage_error_invariants(
        seed1 in arb_seed(),
        seed2 in arb_seed(),
        t_enroll in 10u64..=10_000,
        step in 1u64..=5_000,
        overlap in 0u64..=5_000,
        back_delta in 0u64..=10,
    ) {
        prop_assume!(seed1 != seed2);
        let k1 = SigningKey::from_bytes(&seed1).verifying_key().to_bytes();
        let k2 = SigningKey::from_bytes(&seed2).verifying_key().to_bytes();

        let mut lineage = KeyLineage::new();
        prop_assert!(lineage.is_empty());
        prop_assert_eq!(lineage.len(), 0);
        prop_assert_eq!(lineage.current(), None);

        // Rotate before enroll -> NotEnrolled
        prop_assert_eq!(
            lineage.rotate(k1, t_enroll, overlap),
            Err(LifecycleError::NotEnrolled)
        );

        // Enroll generation 1
        prop_assert_eq!(lineage.enroll(k1, t_enroll), Ok(1));
        prop_assert_eq!(lineage.enroll(k2, t_enroll + 1), Err(LifecycleError::AlreadyEnrolled));

        // Non-monotonic rotation (at <= t_enroll) -> NonMonotonicRotation
        let non_mono = t_enroll.saturating_sub(back_delta);
        prop_assert_eq!(
            lineage.rotate(k2, non_mono, overlap),
            Err(LifecycleError::NonMonotonicRotation {
                current_from: t_enroll,
                at: non_mono,
            })
        );

        // Duplicate key rotation -> DuplicateKey
        let t_rot = t_enroll + step;
        prop_assert_eq!(
            lineage.rotate(k1, t_rot, overlap),
            Err(LifecycleError::DuplicateKey)
        );

        // Valid rotation -> generation 2
        prop_assert_eq!(lineage.rotate(k2, t_rot, overlap), Ok(2));
        prop_assert_eq!(lineage.len(), 2);
        prop_assert!(!lineage.is_empty());

        if let Some(g1) = lineage.generation(1) {
            prop_assert_eq!(g1.generation, 1);
            prop_assert_eq!(g1.supersedes, None);
            prop_assert_eq!(g1.superseded_by, Some(2));
            prop_assert_eq!(g1.valid_from, t_enroll);
            prop_assert_eq!(g1.valid_until, Some(t_rot.saturating_add(overlap)));
            prop_assert!(!g1.is_current());
            prop_assert_eq!(g1.fingerprint().len(), 64);
            prop_assert!(g1.is_expired_at(t_rot.saturating_add(overlap)));
            prop_assert_eq!(g1.remaining_validity_at(t_rot), Some(overlap));
        } else {
            prop_assert!(false, "generation 1 missing");
        }

        if let Some(g2) = lineage.generation(2) {
            prop_assert_eq!(g2.generation, 2);
            prop_assert_eq!(g2.supersedes, Some(1));
            prop_assert_eq!(g2.superseded_by, None);
            prop_assert_eq!(g2.valid_from, t_rot);
            prop_assert_eq!(g2.valid_until, None);
            prop_assert!(g2.is_current());
            prop_assert!(!g2.is_expired_at(u64::MAX));
            prop_assert_eq!(g2.remaining_validity_at(t_rot), None);
        } else {
            prop_assert!(false, "generation 2 missing");
        }
    }

    #[test]
    fn historical_verification_and_overlap_window_boundaries(
        seed1 in arb_seed(),
        seed2 in arb_seed(),
        seed_unknown in arb_seed(),
        t_enroll in 10u64..=10_000,
        step in 1u64..=2_000,
        overlap in 1u64..=2_000,
        msg1 in prop::collection::vec(any::<u8>(), 1..=64),
        msg2 in prop::collection::vec(any::<u8>(), 1..=64),
    ) {
        prop_assume!(seed1 != seed2);
        prop_assume!(seed_unknown != seed1 && seed_unknown != seed2);

        let sk1 = SigningKey::from_bytes(&seed1);
        let pk1 = sk1.verifying_key().to_bytes();
        let sk2 = SigningKey::from_bytes(&seed2);
        let pk2 = sk2.verifying_key().to_bytes();
        let sk_unknown = SigningKey::from_bytes(&seed_unknown);
        let pk_unknown = sk_unknown.verifying_key().to_bytes();

        let t_rot = t_enroll + step;
        let t_end = t_rot + overlap;

        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.enroll(pk1, t_enroll), Ok(1));
        prop_assert_eq!(lineage.rotate(pk2, t_rot, overlap), Ok(2));

        let sig1 = sk1.sign(&msg1).to_bytes();
        let sig2 = sk2.sign(&msg2).to_bytes();
        let sig_unknown = sk_unknown.sign(&msg1).to_bytes();

        // Historical event signed at t_enroll still verifies and attributes to generation 1
        let attr1 = lineage.verify_at(&pk1, &msg1, &sig1, t_enroll);
        prop_assert!(attr1.is_ok());
        if let Ok(a) = attr1 {
            prop_assert_eq!(a.generation, 1);
            prop_assert_eq!(a.fingerprint.len(), 64);
        }

        // Gen 1 remains valid at the last tick of overlap, rejected at t_end and before t_enroll
        prop_assert!(lineage.verify_at(&pk1, &msg1, &sig1, t_end - 1).is_ok());
        prop_assert_eq!(
            lineage.verify_at(&pk1, &msg1, &sig1, t_end),
            Err(LifecycleError::KeyNotValidAtTime {
                generation: 1,
                at: t_end,
            })
        );
        prop_assert_eq!(
            lineage.verify_at(&pk1, &msg1, &sig1, t_enroll - 1),
            Err(LifecycleError::KeyNotValidAtTime {
                generation: 1,
                at: t_enroll - 1,
            })
        );

        // Gen 2 is valid at t_rot and after, rejected before t_rot
        let attr2 = lineage.verify_at(&pk2, &msg2, &sig2, t_rot);
        prop_assert!(attr2.is_ok());
        if let Ok(a) = attr2 {
            prop_assert_eq!(a.generation, 2);
        }
        prop_assert_eq!(
            lineage.verify_at(&pk2, &msg2, &sig2, t_rot - 1),
            Err(LifecycleError::KeyNotValidAtTime {
                generation: 2,
                at: t_rot - 1,
            })
        );

        // Unknown key and tampered signature fail cleanly
        prop_assert_eq!(
            lineage.verify_at(&pk_unknown, &msg1, &sig_unknown, t_rot),
            Err(LifecycleError::UnknownKey)
        );
        let mut bad_sig = sig2;
        bad_sig[0] ^= 0xff;
        prop_assert_eq!(
            lineage.verify_at(&pk2, &msg2, &bad_sig, t_rot),
            Err(LifecycleError::BadSignature)
        );
    }

    #[test]
    fn snapshot_overlap_and_next_expiry_telemetry(
        seed1 in arb_seed(),
        seed2 in arb_seed(),
        seed3 in arb_seed(),
        t1 in 10u64..=1_000,
        d1 in 10u64..=500,
        d2 in 10u64..=500,
        ov1 in 1u64..=500,
        ov2 in 1u64..=500,
    ) {
        prop_assume!(seed1 != seed2 && seed2 != seed3 && seed1 != seed3);
        let k1 = SigningKey::from_bytes(&seed1).verifying_key().to_bytes();
        let k2 = SigningKey::from_bytes(&seed2).verifying_key().to_bytes();
        let k3 = SigningKey::from_bytes(&seed3).verifying_key().to_bytes();

        let t2 = t1 + d1;
        let t3 = t2 + d2;
        let end1 = t2 + ov1;
        let end2 = t3 + ov2;

        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.enroll(k1, t1), Ok(1));
        prop_assert_eq!(lineage.rotate(k2, t2, ov1), Ok(2));
        prop_assert_eq!(lineage.rotate(k3, t3, ov2), Ok(3));

        // At t3: gen 3 is current, gen 2 is in overlap (ov2 >= 1)
        let snap_at_t3 = lineage.snapshot_at(t3);
        prop_assert_eq!(snap_at_t3.total_generations, 3);
        prop_assert_eq!(snap_at_t3.current_generation, Some(3));
        prop_assert!(snap_at_t3.in_overlap_window);
        prop_assert!(snap_at_t3.overlapping_count >= 1);
        let expected_next = if end1 > t3 {
            Some(end1.min(end2))
        } else {
            Some(end2)
        };
        prop_assert_eq!(snap_at_t3.next_expiry, expected_next);

        // After both overlaps expire, only gen 3 remains active
        let after_all = end1.max(end2);
        let snap_after = lineage.snapshot_at(after_all);
        prop_assert_eq!(snap_after.active_at_count, 1);
        prop_assert_eq!(snap_after.overlapping_count, 0);
        prop_assert_eq!(snap_after.expired_count, 2);
        prop_assert!(!snap_after.in_overlap_window);
        prop_assert_eq!(snap_after.next_expiry, None);
        prop_assert_eq!(lineage.active_generations_at(after_all), vec![3]);
    }
}

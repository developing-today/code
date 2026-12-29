//! Property-based tests for `id_sync::federation::slices::b01_key_lifecycle` (Run 174 audit).
//!
//! Covers enrollment and rotation error paths, monotonic generation chains,
//! Ed25519 strict verification and historical attribution preservation across
//! rotations, overlap window boundaries, and `KeyLineageSnapshot` accounting.
//!
//! Refs #10183, #9110, #4406.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b01_key_lifecycle::{KeyLineage, LifecycleError};
use proptest::prelude::*;

proptest! {
    #[test]
    fn enroll_and_rotation_error_paths(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        t0 in 1_u64..=100_000,
        back_delta in 0_u64..=100,
        overlap in 0_u64..=10_000,
    ) {
        let sk_a = SigningKey::from_bytes(&seed_a);
        let sk_b = SigningKey::from_bytes(&seed_b);
        let vk_a = sk_a.verifying_key().to_bytes();
        let vk_b = sk_b.verifying_key().to_bytes();

        let mut lineage = KeyLineage::new();
        prop_assert!(lineage.is_empty());
        prop_assert_eq!(lineage.len(), 0);
        prop_assert_eq!(
            lineage.rotate(vk_a, t0, overlap),
            Err(LifecycleError::NotEnrolled)
        );

        prop_assert_eq!(lineage.enroll(vk_a, t0), Ok(1));
        prop_assert!(!lineage.is_empty());
        prop_assert_eq!(lineage.len(), 1);
        prop_assert_eq!(
            lineage.enroll(vk_b, t0.saturating_add(1)),
            Err(LifecycleError::AlreadyEnrolled)
        );

        let non_mono = t0.saturating_sub(back_delta);
        prop_assert_eq!(
            lineage.rotate(vk_b, non_mono, overlap),
            Err(LifecycleError::NonMonotonicRotation {
                current_from: t0,
                at: non_mono,
            })
        );

        prop_assert_eq!(
            lineage.rotate(vk_a, t0.saturating_add(1), overlap),
            Err(LifecycleError::DuplicateKey)
        );
    }

    #[test]
    fn historical_attribution_persists_and_overlap_boundaries_hold(
        seed1 in any::<[u8; 32]>(),
        seed2 in any::<[u8; 32]>(),
        seed3 in any::<[u8; 32]>(),
        t0 in 10_u64..=100_000,
        delta1 in 1_u64..=10_000,
        delta2 in 1_u64..=10_000,
        overlap1 in 1_u64..=5_000,
        overlap2 in 0_u64..=5_000,
        msg in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        let sk1 = SigningKey::from_bytes(&seed1);
        let sk2 = SigningKey::from_bytes(&seed2);
        let sk3 = SigningKey::from_bytes(&seed3);
        let vk1 = sk1.verifying_key().to_bytes();
        let vk2 = sk2.verifying_key().to_bytes();
        let vk3 = sk3.verifying_key().to_bytes();
        prop_assume!(vk1 != vk2 && vk2 != vk3 && vk1 != vk3);

        let t1 = t0 + delta1;
        let t2 = t1 + delta2;

        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.enroll(vk1, t0), Ok(1));
        prop_assert_eq!(lineage.rotate(vk2, t1, overlap1), Ok(2));
        prop_assert_eq!(lineage.rotate(vk3, t2, overlap2), Ok(3));

        let sig1 = sk1.sign(&msg).to_bytes();
        let attr_orig = lineage.verify_at(&vk1, &msg, &sig1, t0).unwrap();
        prop_assert_eq!(attr_orig.generation, 1);
        prop_assert_eq!(attr_orig.fingerprint.len(), 64);
        prop_assert_eq!(
            attr_orig.fingerprint,
            lineage.generation(1).unwrap().fingerprint()
        );

        // Inside overlap window of generation 1.
        let attr_overlap = lineage.verify_at(&vk1, &msg, &sig1, t1).unwrap();
        prop_assert_eq!(attr_overlap.generation, 1);

        // Before valid_from and at exact valid_until both fail with KeyNotValidAtTime.
        prop_assert_eq!(
            lineage.verify_at(&vk1, &msg, &sig1, t0 - 1),
            Err(LifecycleError::KeyNotValidAtTime {
                generation: 1,
                at: t0 - 1,
            })
        );
        let expiry1 = t1 + overlap1;
        prop_assert_eq!(
            lineage.verify_at(&vk1, &msg, &sig1, expiry1),
            Err(LifecycleError::KeyNotValidAtTime {
                generation: 1,
                at: expiry1,
            })
        );

        // Tampering a signature byte fails with BadSignature at a valid time.
        let mut bad_sig = sig1;
        bad_sig[0] ^= 0x01;
        prop_assert_eq!(
            lineage.verify_at(&vk1, &msg, &bad_sig, t0),
            Err(LifecycleError::BadSignature)
        );

        // Unknown key fails with UnknownKey.
        let unknown = SigningKey::from_bytes(&[0xfe_u8; 32]).verifying_key().to_bytes();
        if unknown != vk1 && unknown != vk2 && unknown != vk3 {
            prop_assert_eq!(
                lineage.verify_at(&unknown, &msg, &sig1, t0),
                Err(LifecycleError::UnknownKey)
            );
        }
    }

    #[test]
    fn snapshot_and_active_generations_accounting_invariants(
        seed1 in any::<[u8; 32]>(),
        seed2 in any::<[u8; 32]>(),
        seed3 in any::<[u8; 32]>(),
        t0 in 0_u64..=50_000,
        delta1 in 1_u64..=10_000,
        delta2 in 1_u64..=10_000,
        overlap1 in 0_u64..=10_000,
        overlap2 in 0_u64..=10_000,
        probe in 0_u64..=90_000,
    ) {
        let vk1 = SigningKey::from_bytes(&seed1).verifying_key().to_bytes();
        let vk2 = SigningKey::from_bytes(&seed2).verifying_key().to_bytes();
        let vk3 = SigningKey::from_bytes(&seed3).verifying_key().to_bytes();
        prop_assume!(vk1 != vk2 && vk2 != vk3 && vk1 != vk3);

        let mut lineage = KeyLineage::new();
        lineage.enroll(vk1, t0).unwrap();
        lineage.rotate(vk2, t0 + delta1, overlap1).unwrap();
        lineage.rotate(vk3, t0 + delta1 + delta2, overlap2).unwrap();

        prop_assert!(lineage.generation(0).is_none());
        prop_assert!(lineage.generation(4).is_none());
        for g in 1_u64..=3 {
            let rec = lineage.generation(g).unwrap();
            prop_assert_eq!(rec.generation, g);
            prop_assert_eq!(rec.is_current(), g == 3);
        }

        let active = lineage.active_generations_at(probe);
        let snap = lineage.snapshot_at(probe);
        prop_assert_eq!(snap.total_generations, 3);
        prop_assert_eq!(snap.current_generation, Some(3));
        prop_assert_eq!(snap.active_at_count, active.len());
        prop_assert!(snap.overlapping_count <= snap.active_at_count);
        prop_assert_eq!(snap.in_overlap_window, snap.overlapping_count > 0);
        prop_assert!(snap.active_at_count + snap.expired_count <= snap.total_generations);
        prop_assert!(snap.next_expiry.is_none_or(|exp| exp > probe));
        prop_assert!(active.windows(2).all(|w| w[0] < w[1]));
    }
}

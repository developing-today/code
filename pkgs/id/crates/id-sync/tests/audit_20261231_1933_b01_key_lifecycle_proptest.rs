//! Property-based audit tests for `id_sync::federation::slices::b01_key_lifecycle`
//! (Crate Audit 1A `id-sync`, Run `20261231-1933`; `Refs #4406`, `Refs #25105`).
//!
//! Covers key enrollment and monotonic rotation guards, historical attribution
//! preservation across rotations and overlap boundaries, unknown-key and
//! tampered-signature rejection, point-in-time `snapshot_at` observability,
//! and saturating overlap bounds.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::federation::slices::b01_key_lifecycle::{
    Attribution, KeyLineage, KeyLineageSnapshot, LifecycleError,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn enroll_rotate_monotonicity_and_duplicate_key_guards(
        seed_1 in any::<[u8; 32]>(),
        seed_2 in any::<[u8; 32]>(),
        t0 in 10u64..10_000,
        delta in 1u64..5_000,
        overlap in 0u64..1_000,
    ) {
        prop_assume!(seed_1 != seed_2);
        let vk1 = SigningKey::from_bytes(&seed_1).verifying_key().to_bytes();
        let vk2 = SigningKey::from_bytes(&seed_2).verifying_key().to_bytes();
        let t1 = t0 + delta;

        let mut lineage = KeyLineage::new();
        prop_assert!(lineage.is_empty());
        prop_assert_eq!(lineage.len(), 0);
        prop_assert_eq!(lineage.current(), None);

        // Rotating before enrollment fails with NotEnrolled.
        prop_assert_eq!(lineage.rotate(vk1, t0, overlap), Err(LifecycleError::NotEnrolled));

        // Enroll generation 1; second enrollment fails with AlreadyEnrolled.
        prop_assert_eq!(lineage.enroll(vk1, t0), Ok(1));
        prop_assert_eq!(lineage.enroll(vk2, t1), Err(LifecycleError::AlreadyEnrolled));

        // Non-monotonic rotation (at <= t0) fails without mutating lineage.
        prop_assert_eq!(
            lineage.rotate(vk2, t0, overlap),
            Err(LifecycleError::NonMonotonicRotation {
                current_from: t0,
                at: t0,
            })
        );
        prop_assert_eq!(
            lineage.rotate(vk2, t0 - 1, overlap),
            Err(LifecycleError::NonMonotonicRotation {
                current_from: t0,
                at: t0 - 1,
            })
        );

        // Reusing an already-enrolled verifying key fails with DuplicateKey.
        prop_assert_eq!(lineage.rotate(vk1, t1, overlap), Err(LifecycleError::DuplicateKey));
        prop_assert_eq!(lineage.len(), 1);

        // Valid rotation links gen 1 <-> gen 2 cleanly.
        prop_assert_eq!(lineage.rotate(vk2, t1, overlap), Ok(2));
        prop_assert_eq!(lineage.len(), 2);
        let g1 = lineage.generation(1).unwrap();
        let g2 = lineage.generation(2).unwrap();
        prop_assert_eq!(g1.supersedes, None);
        prop_assert_eq!(g1.superseded_by, Some(2));
        prop_assert_eq!(g1.valid_until, Some(t1.saturating_add(overlap)));
        prop_assert_eq!(g2.supersedes, Some(1));
        prop_assert_eq!(g2.superseded_by, None);
        prop_assert_eq!(g2.valid_until, None);
        prop_assert_eq!(lineage.current(), Some(g2));
    }

    #[test]
    fn historical_attribution_preserved_and_overlap_boundaries_enforced(
        seed_1 in any::<[u8; 32]>(),
        seed_2 in any::<[u8; 32]>(),
        t0 in 100u64..10_000,
        delta in 10u64..5_000,
        overlap in 1u64..1_000,
        msg in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        prop_assume!(seed_1 != seed_2);
        let sk1 = SigningKey::from_bytes(&seed_1);
        let sk2 = SigningKey::from_bytes(&seed_2);
        let vk1 = sk1.verifying_key().to_bytes();
        let vk2 = sk2.verifying_key().to_bytes();
        let sig1 = sk1.sign(&msg).to_bytes();
        let sig2 = sk2.sign(&msg).to_bytes();
        let t1 = t0 + delta;

        let mut lineage = KeyLineage::new();
        lineage.enroll(vk1, t0).unwrap();
        lineage.rotate(vk2, t1, overlap).unwrap();

        let fp1 = lineage.generation(1).unwrap().fingerprint();
        let fp2 = lineage.generation(2).unwrap().fingerprint();
        prop_assert_eq!(fp1.len(), 64);
        prop_assert!(fp1.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));

        // Historical event at t0 still attributes to gen 1 after rotation.
        prop_assert_eq!(
            lineage.verify_at(&vk1, &msg, &sig1, t0),
            Ok(Attribution {
                generation: 1,
                fingerprint: fp1.clone(),
            })
        );

        // Last inclusive instant of overlap [t1, t1 + overlap) verifies under gen 1.
        prop_assert_eq!(
            lineage.verify_at(&vk1, &msg, &sig1, t1 + overlap - 1),
            Ok(Attribution {
                generation: 1,
                fingerprint: fp1,
            })
        );

        // At and after t1 + overlap, gen 1 is rejected as KeyNotValidAtTime.
        prop_assert_eq!(
            lineage.verify_at(&vk1, &msg, &sig1, t1 + overlap),
            Err(LifecycleError::KeyNotValidAtTime {
                generation: 1,
                at: t1 + overlap,
            })
        );

        // Gen 2 rejects before t1 and verifies at t1.
        prop_assert_eq!(
            lineage.verify_at(&vk2, &msg, &sig2, t1 - 1),
            Err(LifecycleError::KeyNotValidAtTime {
                generation: 2,
                at: t1 - 1,
            })
        );
        prop_assert_eq!(
            lineage.verify_at(&vk2, &msg, &sig2, t1),
            Ok(Attribution {
                generation: 2,
                fingerprint: fp2,
            })
        );
    }

    #[test]
    fn verify_at_rejects_unknown_key_and_tampered_signature(
        seed_1 in any::<[u8; 32]>(),
        seed_unknown in any::<[u8; 32]>(),
        t0 in 10u64..10_000,
        msg in prop::collection::vec(any::<u8>(), 1..=128),
        flip_idx in 0usize..64,
        flip_mask in 1u8..=u8::MAX,
    ) {
        prop_assume!(seed_1 != seed_unknown);
        let sk1 = SigningKey::from_bytes(&seed_1);
        let vk1 = sk1.verifying_key().to_bytes();
        let sig1 = sk1.sign(&msg).to_bytes();

        let sk_u = SigningKey::from_bytes(&seed_unknown);
        let vk_u = sk_u.verifying_key().to_bytes();
        let sig_u = sk_u.sign(&msg).to_bytes();

        let mut lineage = KeyLineage::new();
        lineage.enroll(vk1, t0).unwrap();

        prop_assert_eq!(
            lineage.verify_at(&vk_u, &msg, &sig_u, t0),
            Err(LifecycleError::UnknownKey)
        );

        let mut bad_sig = sig1;
        bad_sig[flip_idx] ^= flip_mask;
        prop_assert_eq!(
            lineage.verify_at(&vk1, &msg, &bad_sig, t0),
            Err(LifecycleError::BadSignature)
        );

        let mut bad_msg = msg;
        bad_msg[0] ^= flip_mask;
        prop_assert_eq!(
            lineage.verify_at(&vk1, &bad_msg, &sig1, t0),
            Err(LifecycleError::BadSignature)
        );
    }

    #[test]
    fn snapshot_at_and_generation_observability_invariants(
        k1 in any::<[u8; 32]>(),
        k2 in any::<[u8; 32]>(),
        t0 in 10u64..10_000,
        delta in 10u64..5_000,
        overlap in 2u64..1_000,
    ) {
        prop_assume!(k1 != k2);
        let t1 = t0 + delta;
        let expiry = t1 + overlap;

        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.generation(0), None);
        lineage.enroll(k1, t0).unwrap();
        lineage.rotate(k2, t1, overlap).unwrap();

        let g1 = lineage.generation(1).unwrap();
        let g2 = lineage.generation(2).unwrap();
        prop_assert!(!g1.is_current());
        prop_assert!(g2.is_current());
        prop_assert_eq!(g1.remaining_validity_at(t1), Some(overlap));
        prop_assert_eq!(g1.remaining_validity_at(expiry), Some(0));
        prop_assert_eq!(g2.remaining_validity_at(t1), None);

        // During overlap window [t1, expiry): both generations active.
        prop_assert_eq!(lineage.active_generations_at(t1), vec![1, 2]);
        prop_assert_eq!(
            lineage.snapshot_at(t1),
            KeyLineageSnapshot {
                total_generations: 2,
                current_generation: Some(2),
                active_at_count: 2,
                overlapping_count: 1,
                expired_count: 0,
                in_overlap_window: true,
                next_expiry: Some(expiry),
            }
        );

        // At expiry: gen 1 expired, only gen 2 active.
        prop_assert_eq!(lineage.active_generations_at(expiry), vec![2]);
        prop_assert_eq!(
            lineage.snapshot_at(expiry),
            KeyLineageSnapshot {
                total_generations: 2,
                current_generation: Some(2),
                active_at_count: 1,
                overlapping_count: 0,
                expired_count: 1,
                in_overlap_window: false,
                next_expiry: None,
            }
        );
    }

    #[test]
    fn multi_rotation_chain_and_saturating_overlap_bounds(
        k1 in any::<[u8; 32]>(),
        k2 in any::<[u8; 32]>(),
        k3 in any::<[u8; 32]>(),
        t0 in 1u64..10_000,
    ) {
        prop_assume!(k1 != k2 && k2 != k3 && k1 != k3);
        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.enroll(k1, t0), Ok(1));
        prop_assert_eq!(lineage.rotate(k2, t0 + 10, u64::MAX), Ok(2));
        prop_assert_eq!(lineage.rotate(k3, t0 + 20, 5), Ok(3));

        prop_assert_eq!(lineage.generation(1).unwrap().valid_until, Some(u64::MAX));
        prop_assert_eq!(lineage.generation(2).unwrap().valid_until, Some(t0 + 25));
        prop_assert_eq!(lineage.generation(3).unwrap().valid_until, None);
        prop_assert_eq!(lineage.generations().len(), 3);

        let errors = [
            LifecycleError::AlreadyEnrolled,
            LifecycleError::NotEnrolled,
            LifecycleError::DuplicateKey,
            LifecycleError::NonMonotonicRotation {
                current_from: t0,
                at: t0,
            },
            LifecycleError::UnknownKey,
            LifecycleError::KeyNotValidAtTime {
                generation: 1,
                at: t0,
            },
            LifecycleError::BadSignature,
        ];
        for err in errors {
            prop_assert!(!err.to_string().is_empty());
        }
    }
}

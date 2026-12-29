//! Property-based invariants for `federation::slices::b01_key_lifecycle`.
//!
//! Covers key enrollment, monotonic rotation with overlap windows, historical
//! attribution preservation across rotations, `KeyGeneration` validity window
//! helpers, `KeyLineageSnapshot` accounting, and `LifecycleError` paths.

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b01_key_lifecycle::{
    KeyLineage, LifecycleError,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn enroll_rotate_and_historical_attribution_invariants(
        seed1 in any::<[u8; 32]>(),
        seed2 in any::<[u8; 32]>(),
        seed3 in any::<[u8; 32]>(),
        t0 in 10u64..1_000,
        step1 in 1u64..500,
        step2 in 1u64..500,
        overlap in 10u64..200,
        msg in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        let sk1 = SigningKey::from_bytes(&seed1);
        let sk2 = SigningKey::from_bytes(&seed2);
        let sk3 = SigningKey::from_bytes(&seed3);
        let vk1 = sk1.verifying_key().to_bytes();
        let vk2 = sk2.verifying_key().to_bytes();
        let vk3 = sk3.verifying_key().to_bytes();
        prop_assume!(vk1 != vk2 && vk2 != vk3 && vk1 != vk3);

        let t1 = t0.saturating_add(step1);
        let t2 = t1.saturating_add(step2);

        let mut lineage = KeyLineage::new();
        prop_assert!(lineage.is_empty());
        prop_assert_eq!(lineage.enroll(vk1, t0), Ok(1));
        prop_assert_eq!(lineage.rotate(vk2, t1, overlap), Ok(2));
        prop_assert_eq!(lineage.rotate(vk3, t2, overlap), Ok(3));
        prop_assert_eq!(lineage.len(), 3);
        prop_assert!(!lineage.is_empty());

        if let Some(cur) = lineage.current() {
            prop_assert_eq!(cur.generation, 3);
            prop_assert!(cur.is_current());
            prop_assert_eq!(cur.supersedes, Some(2));
            prop_assert_eq!(cur.superseded_by, None);
        } else {
            prop_assert!(false, "expected current generation");
        }

        if let Some(gen1) = lineage.generation(1) {
            prop_assert!(!gen1.is_current());
            prop_assert_eq!(gen1.superseded_by, Some(2));
            prop_assert!(gen1.covers(t0));
            // Coverage is half-open [valid_from, valid_until): the outgoing
            // generation covers up to (but not including) t1 + overlap.
            prop_assert!(gen1.covers(t1.saturating_add(overlap).saturating_sub(1)));
            prop_assert!(!gen1.covers(t1.saturating_add(overlap)));
            let past_gen1 = t1.saturating_add(overlap).saturating_add(1);
            prop_assert!(!gen1.covers(past_gen1));
            prop_assert!(gen1.is_expired_at(past_gen1));
            prop_assert_eq!(gen1.remaining_validity_at(past_gen1), Some(0));
        } else {
            prop_assert!(false, "expected generation 1");
        }

        let sig1 = sk1.sign(&msg).to_bytes();
        let attr = lineage.verify_at(&vk1, &msg, &sig1, t0);
        prop_assert!(attr.is_ok());
        if let Ok(a) = attr {
            prop_assert_eq!(a.generation, 1);
            prop_assert!(!a.fingerprint.is_empty());
        }

        let past_gen1 = t1.saturating_add(overlap).saturating_add(1);
        prop_assert_eq!(
            lineage.verify_at(&vk1, &msg, &sig1, past_gen1),
            Err(LifecycleError::KeyNotValidAtTime {
                generation: 1,
                at: past_gen1,
            })
        );

        let mut bad_sig = sig1;
        bad_sig[0] ^= 0xFF;
        prop_assert_eq!(
            lineage.verify_at(&vk1, &msg, &bad_sig, t0),
            Err(LifecycleError::BadSignature)
        );

        let snap = lineage.snapshot_at(t1);
        prop_assert_eq!(snap.total_generations, 3);
        prop_assert_eq!(snap.current_generation, Some(3));
        prop_assert_eq!(snap.active_at_count, lineage.active_generations_at(t1).len());
        prop_assert_eq!(snap.in_overlap_window, snap.active_at_count > 1);
    }

    #[test]
    fn non_monotonic_and_duplicate_rotations_are_rejected(
        seed1 in any::<[u8; 32]>(),
        seed2 in any::<[u8; 32]>(),
        t0 in 10u64..1_000,
        back in 0u64..10,
    ) {
        let vk1 = SigningKey::from_bytes(&seed1).verifying_key().to_bytes();
        let vk2 = SigningKey::from_bytes(&seed2).verifying_key().to_bytes();
        prop_assume!(vk1 != vk2);

        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.rotate(vk1, t0, 5), Err(LifecycleError::NotEnrolled));
        prop_assert_eq!(lineage.enroll(vk1, t0), Ok(1));
        prop_assert_eq!(lineage.enroll(vk2, t0.saturating_add(1)), Err(LifecycleError::AlreadyEnrolled));

        let bad_at = t0.saturating_sub(back);
        prop_assert_eq!(
            lineage.rotate(vk2, bad_at, 5),
            Err(LifecycleError::NonMonotonicRotation {
                current_from: t0,
                at: bad_at,
            })
        );
        prop_assert_eq!(
            lineage.rotate(vk1, t0.saturating_add(1), 5),
            Err(LifecycleError::DuplicateKey)
        );
        prop_assert_eq!(
            lineage.verify_at(&vk2, b"m", &[0u8; 64], t0),
            Err(LifecycleError::UnknownKey)
        );
    }
}

#[test]
fn empty_lineage_snapshot_boundaries() {
    let lineage = KeyLineage::new();
    assert!(lineage.is_empty());
    assert_eq!(lineage.len(), 0);
    assert_eq!(lineage.current(), None);
    assert!(lineage.generations().is_empty());
    let snap = lineage.snapshot_at(0);
    assert_eq!(snap.total_generations, 0);
    assert_eq!(snap.current_generation, None);
    assert_eq!(snap.active_at_count, 0);
    assert!(!snap.in_overlap_window);
    assert_eq!(snap.next_expiry, None);
}

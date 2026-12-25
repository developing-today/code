//! Property-based audit suite for `id_sync::federation::slices::b01_key_lifecycle`
//! (`Refs #4406`, `Refs #25105`).
//!
//! Covers key enrollment and monotonic rotation chains, Ed25519 strict
//! verification and historical attribution preservation across rotations,
//! generation overlap window boundaries and `u64::MAX` saturating overlap,
//! all `LifecycleError` variants, and `KeyLineageSnapshot` /
//! `active_generations_at` accounting invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b01_key_lifecycle::{
    KeyLineage, LifecycleError,
};
use proptest::prelude::*;

fn make_signing_key(seed: [u8; 32]) -> SigningKey {
    SigningKey::from_bytes(&seed)
}

proptest! {
    #[test]
    fn historical_attribution_persists_across_rotations_and_window_bounds_enforced(
        seed1 in any::<[u8; 32]>(),
        seed2 in any::<[u8; 32]>(),
        seed3 in any::<[u8; 32]>(),
        t0 in 1u64..=1_000_000u64,
        dt1 in 1u64..=10_000u64,
        dt2 in 1u64..=10_000u64,
        overlap1 in 0u64..=5_000u64,
        overlap2 in 0u64..=5_000u64,
        msg in prop::collection::vec(any::<u8>(), 0..=128),
        flip_idx in any::<usize>(),
    ) {
        let sk1 = make_signing_key(seed1);
        let sk2 = make_signing_key(seed2);
        let sk3 = make_signing_key(seed3);
        let vk1 = sk1.verifying_key().to_bytes();
        let vk2 = sk2.verifying_key().to_bytes();
        let vk3 = sk3.verifying_key().to_bytes();
        prop_assume!(vk1 != vk2 && vk2 != vk3 && vk1 != vk3);

        let t1 = t0.saturating_add(dt1);
        let t2 = t1.saturating_add(dt2);

        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.enroll(vk1, t0), Ok(1));
        prop_assert_eq!(lineage.rotate(vk2, t1, overlap1), Ok(2));
        prop_assert_eq!(lineage.rotate(vk3, t2, overlap2), Ok(3));
        prop_assert_eq!(lineage.len(), 3);
        prop_assert!(!lineage.is_empty());

        let sig1 = sk1.sign(&msg).to_bytes();
        let sig2 = sk2.sign(&msg).to_bytes();
        let sig3 = sk3.sign(&msg).to_bytes();

        // Gen 1 signature at t0 still verifies and attributes to generation 1 after rotations.
        let attr1 = lineage.verify_at(&vk1, &msg, &sig1, t0).unwrap();
        prop_assert_eq!(attr1.generation, 1);
        prop_assert_eq!(attr1.fingerprint.len(), 64);
        prop_assert_eq!(
            attr1.fingerprint,
            lineage.generation(1).unwrap().fingerprint()
        );

        // Before valid_from fails with KeyNotValidAtTime.
        prop_assert_eq!(
            lineage.verify_at(&vk1, &msg, &sig1, t0 - 1),
            Err(LifecycleError::KeyNotValidAtTime {
                generation: 1,
                at: t0 - 1,
            })
        );

        // At exact valid_until (exclusive), gen 1 is expired.
        let g1_until = t1.saturating_add(overlap1);
        prop_assert_eq!(
            lineage.verify_at(&vk1, &msg, &sig1, g1_until),
            Err(LifecycleError::KeyNotValidAtTime {
                generation: 1,
                at: g1_until,
            })
        );
        if overlap1 > 0 {
            let inside = g1_until - 1;
            prop_assert_eq!(lineage.verify_at(&vk1, &msg, &sig1, inside).unwrap().generation, 1);
        }

        // Gen 2 verifies at t1, Gen 3 verifies at t2 and far future.
        prop_assert_eq!(lineage.verify_at(&vk2, &msg, &sig2, t1).unwrap().generation, 2);
        prop_assert_eq!(
            lineage.verify_at(&vk3, &msg, &sig3, t2.saturating_add(99_999)).unwrap().generation,
            3
        );

        // Tampered signature fails with BadSignature inside valid window.
        let mut bad_sig = sig3;
        let byte_pos = flip_idx % 64;
        bad_sig[byte_pos] ^= 0x01;
        prop_assert_eq!(
            lineage.verify_at(&vk3, &msg, &bad_sig, t2),
            Err(LifecycleError::BadSignature)
        );
    }

    #[test]
    fn lifecycle_error_guards_and_saturating_overlap(
        seed1 in any::<[u8; 32]>(),
        seed2 in any::<[u8; 32]>(),
        seed_unknown in any::<[u8; 32]>(),
        t0 in 10u64..=100_000u64,
        bad_dt in 0u64..=10u64,
    ) {
        let sk1 = make_signing_key(seed1);
        let sk2 = make_signing_key(seed2);
        let sk_unknown = make_signing_key(seed_unknown);
        let vk1 = sk1.verifying_key().to_bytes();
        let vk2 = sk2.verifying_key().to_bytes();
        let vk_unknown = sk_unknown.verifying_key().to_bytes();
        prop_assume!(vk1 != vk2 && vk1 != vk_unknown && vk2 != vk_unknown);

        let mut lineage = KeyLineage::new();
        // Rotate before enroll fails.
        prop_assert_eq!(lineage.rotate(vk1, t0, 10), Err(LifecycleError::NotEnrolled));

        // Enroll once succeeds; second enroll fails.
        prop_assert_eq!(lineage.enroll(vk1, t0), Ok(1));
        prop_assert_eq!(lineage.enroll(vk2, t0 + 1), Err(LifecycleError::AlreadyEnrolled));

        // Non-monotonic rotation fails.
        let non_mono = t0.saturating_sub(bad_dt);
        prop_assert_eq!(
            lineage.rotate(vk2, non_mono, 10),
            Err(LifecycleError::NonMonotonicRotation {
                current_from: t0,
                at: non_mono,
            })
        );

        // Duplicate key fails.
        prop_assert_eq!(lineage.rotate(vk1, t0 + 1, 10), Err(LifecycleError::DuplicateKey));

        // Unknown key verification fails.
        let sig_u = sk_unknown.sign(b"probe").to_bytes();
        prop_assert_eq!(
            lineage.verify_at(&vk_unknown, b"probe", &sig_u, t0),
            Err(LifecycleError::UnknownKey)
        );

        // Saturating overlap at u64::MAX does not panic or wrap.
        prop_assert_eq!(lineage.rotate(vk2, t0 + 1, u64::MAX), Ok(2));
        let g1 = lineage.generation(1).unwrap();
        prop_assert_eq!(g1.valid_until, Some(u64::MAX));
        prop_assert!(g1.covers(u64::MAX - 1));
        prop_assert!(!g1.covers(u64::MAX));
    }

    #[test]
    fn snapshot_and_active_generations_invariants(
        steps in prop::collection::vec((1u64..=500u64, 0u64..=1000u64), 1..=6),
        probe_time in 0u64..=5000u64,
    ) {
        let mut lineage = KeyLineage::new();
        let mut now = 100u64;
        for (idx, (dt, overlap)) in steps.iter().enumerate() {
            let mut key = [0u8; 32];
            key[0] = u8::try_from(idx + 1).unwrap();
            if idx == 0 {
                lineage.enroll(key, now).unwrap();
            } else {
                now = now.saturating_add(*dt);
                lineage.rotate(key, now, *overlap).unwrap();
            }
        }

        let snap = lineage.snapshot_at(probe_time);
        let active = lineage.active_generations_at(probe_time);

        prop_assert_eq!(snap.total_generations, lineage.len());
        prop_assert_eq!(snap.current_generation, lineage.current().map(|g| g.generation));
        prop_assert_eq!(snap.active_at_count, active.len());
        prop_assert!(snap.overlapping_count <= snap.active_at_count);
        prop_assert_eq!(snap.in_overlap_window, snap.overlapping_count > 0);
        prop_assert!(snap.expired_count + snap.active_at_count <= snap.total_generations);

        let expected_next_expiry = lineage
            .generations()
            .iter()
            .filter_map(|g| g.valid_until)
            .filter(|&until| until > probe_time)
            .min();
        prop_assert_eq!(snap.next_expiry, expected_next_expiry);

        // Generation lookup bounds: 0 and len+1 return None; 1..=len return Some.
        prop_assert_eq!(lineage.generation(0), None);
        let over = u64::try_from(lineage.len() + 1).unwrap();
        prop_assert_eq!(lineage.generation(over), None);
        for idx in 1..=lineage.len() {
            let gen_num = u64::try_from(idx).unwrap();
            let g = lineage.generation(gen_num).unwrap();
            prop_assert_eq!(g.generation, gen_num);
            prop_assert_eq!(g.is_current(), idx == lineage.len());
        }
    }
}

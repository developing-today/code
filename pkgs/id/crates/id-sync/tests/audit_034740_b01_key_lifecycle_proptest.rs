//! Property-based audit tests for `id_sync::federation::slices::b01_key_lifecycle`
//! (slice B01, Refs #10183, #4406, #25105).
//!
//! Producer-authored static audit suite covering:
//! - Enrollment, strict Ed25519 verification, and historical attribution preservation across
//!   key rotations (including after the outgoing key's overlap window has closed).
//! - Exact overlap window boundaries (`valid_from`, `valid_until`, `covers`, `is_expired_at`,
//!   `remaining_validity_at`) and `snapshot_at` observability invariants.
//! - Atomic refusal of `AlreadyEnrolled`, `NotEnrolled`, `NonMonotonicRotation`, and
//!   `DuplicateKey`.
//! - Rejection of `UnknownKey`, `KeyNotValidAtTime`, and `BadSignature` (tampered message or
//!   corrupted signature).
//! - Generation lookup (`generation(n)`) and doubly-linked `supersedes`/`superseded_by` chain.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b01_key_lifecycle::{KeyLineage, LifecycleError};
use proptest::prelude::*;

fn keypair(seed: [u8; 32]) -> (SigningKey, [u8; 32]) {
    let sk = SigningKey::from_bytes(&seed);
    let vk = sk.verifying_key().to_bytes();
    (sk, vk)
}

proptest! {
    #[test]
    fn prop_enroll_verify_and_historical_preservation_across_rotations(
        seed1 in any::<[u8; 32]>(),
        seed2 in any::<[u8; 32]>(),
        t0 in 10u64..=10_000,
        step in 1u64..=1_000,
        overlap in 0u64..=500,
        msg1 in proptest::collection::vec(any::<u8>(), 1..64),
        msg2 in proptest::collection::vec(any::<u8>(), 1..64),
    ) {
        let (sk1, vk1) = keypair(seed1);
        let (sk2, vk2) = keypair(seed2);
        prop_assume!(vk1 != vk2);

        let t1 = t0 + step;
        let mut lineage = KeyLineage::new();
        prop_assert!(lineage.is_empty());
        prop_assert_eq!(lineage.enroll(vk1, t0), Ok(1));
        prop_assert_eq!(lineage.len(), 1);

        let sig1 = sk1.sign(&msg1).to_bytes();
        let attr1_before = lineage.verify_at(&vk1, &msg1, &sig1, t0).unwrap();
        prop_assert_eq!(attr1_before.generation, 1);
        prop_assert_eq!(attr1_before.fingerprint.len(), 64);
        prop_assert!(attr1_before.fingerprint.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));

        // Rotate to generation 2 at t1 with overlap.
        prop_assert_eq!(lineage.rotate(vk2, t1, overlap), Ok(2));
        prop_assert_eq!(lineage.len(), 2);

        // Historical event signed at t0 by gen 1 STILL verifies with identical attribution.
        let attr1_after = lineage.verify_at(&vk1, &msg1, &sig1, t0).unwrap();
        prop_assert_eq!(&attr1_after, &attr1_before);

        // Gen 2 signs at t1 + overlap and verifies as generation 2.
        let t_after_overlap = t1 + overlap;
        let sig2 = sk2.sign(&msg2).to_bytes();
        let attr2 = lineage.verify_at(&vk2, &msg2, &sig2, t_after_overlap).unwrap();
        prop_assert_eq!(attr2.generation, 2);
        prop_assert_ne!(attr2.fingerprint, attr1_after.fingerprint);

        // Gen 1 cannot sign at or after t1 + overlap.
        prop_assert_eq!(
            lineage.verify_at(&vk1, &msg1, &sig1, t_after_overlap),
            Err(LifecycleError::KeyNotValidAtTime {
                generation: 1,
                at: t_after_overlap,
            })
        );
    }

    #[test]
    fn prop_overlap_window_boundary_and_snapshot_observability(
        seed1 in any::<[u8; 32]>(),
        seed2 in any::<[u8; 32]>(),
        t0 in 10u64..=10_000,
        step in 1u64..=500,
        overlap in 1u64..=500,
        in_offset in 0u64..=500,
    ) {
        let (_, vk1) = keypair(seed1);
        let (_, vk2) = keypair(seed2);
        prop_assume!(vk1 != vk2);

        let t1 = t0 + step;
        let t_in = t1 + (in_offset % overlap);
        let t_end = t1 + overlap;

        let mut lineage = KeyLineage::new();
        lineage.enroll(vk1, t0).unwrap();
        lineage.rotate(vk2, t1, overlap).unwrap();

        let g1 = lineage.generation(1).unwrap();
        let g2 = lineage.generation(2).unwrap();
        prop_assert!(!g1.is_current());
        prop_assert!(g2.is_current());
        prop_assert!(g1.covers(t_in));
        prop_assert!(g2.covers(t_in));
        prop_assert!(!g1.is_expired_at(t_in));
        prop_assert!(g1.is_expired_at(t_end));
        prop_assert_eq!(g1.remaining_validity_at(t_in), Some(t_end - t_in));
        prop_assert_eq!(g1.remaining_validity_at(t_end), Some(0));
        prop_assert_eq!(g2.remaining_validity_at(t_end), None);

        // Inside overlap window.
        prop_assert_eq!(lineage.active_generations_at(t_in), vec![1, 2]);
        let snap_in = lineage.snapshot_at(t_in);
        prop_assert_eq!(snap_in.total_generations, 2);
        prop_assert_eq!(snap_in.current_generation, Some(2));
        prop_assert_eq!(snap_in.active_at_count, 2);
        prop_assert_eq!(snap_in.overlapping_count, 1);
        prop_assert_eq!(snap_in.expired_count, 0);
        prop_assert!(snap_in.in_overlap_window);
        prop_assert_eq!(snap_in.next_expiry, Some(t_end));

        // At expiry boundary.
        prop_assert_eq!(lineage.active_generations_at(t_end), vec![2]);
        let snap_end = lineage.snapshot_at(t_end);
        prop_assert_eq!(snap_end.active_at_count, 1);
        prop_assert_eq!(snap_end.overlapping_count, 0);
        prop_assert_eq!(snap_end.expired_count, 1);
        prop_assert!(!snap_end.in_overlap_window);
        prop_assert_eq!(snap_end.next_expiry, None);
    }

    #[test]
    fn prop_non_monotonic_rotation_and_duplicate_key_rejected_atomically(
        seed1 in any::<[u8; 32]>(),
        seed2 in any::<[u8; 32]>(),
        t0 in 10u64..=10_000,
        back_delta in 0u64..=10,
    ) {
        let (_, vk1) = keypair(seed1);
        let (_, vk2) = keypair(seed2);
        prop_assume!(vk1 != vk2);

        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.rotate(vk1, t0, 10), Err(LifecycleError::NotEnrolled));

        lineage.enroll(vk1, t0).unwrap();
        prop_assert_eq!(lineage.enroll(vk2, t0 + 1), Err(LifecycleError::AlreadyEnrolled));

        let bad_at = t0 - back_delta;
        prop_assert_eq!(
            lineage.rotate(vk2, bad_at, 10),
            Err(LifecycleError::NonMonotonicRotation {
                current_from: t0,
                at: bad_at,
            })
        );
        prop_assert_eq!(
            lineage.rotate(vk1, t0 + 1, 10),
            Err(LifecycleError::DuplicateKey)
        );
        prop_assert_eq!(lineage.len(), 1);
        prop_assert!(lineage.current().unwrap().is_current());
    }

    #[test]
    fn prop_unknown_key_tampered_message_and_bad_signature_rejected(
        seed1 in any::<[u8; 32]>(),
        seed_unknown in any::<[u8; 32]>(),
        t0 in 10u64..=10_000,
        msg in proptest::collection::vec(any::<u8>(), 1..64),
        flip_idx in 0usize..64,
    ) {
        let (sk1, vk1) = keypair(seed1);
        let (_, vk_unknown) = keypair(seed_unknown);
        prop_assume!(vk1 != vk_unknown);

        let mut lineage = KeyLineage::new();
        lineage.enroll(vk1, t0).unwrap();

        let sig = sk1.sign(&msg).to_bytes();

        // Unknown key -> UnknownKey.
        prop_assert_eq!(
            lineage.verify_at(&vk_unknown, &msg, &sig, t0),
            Err(LifecycleError::UnknownKey)
        );

        // Before valid_from -> KeyNotValidAtTime.
        prop_assert_eq!(
            lineage.verify_at(&vk1, &msg, &sig, t0 - 1),
            Err(LifecycleError::KeyNotValidAtTime {
                generation: 1,
                at: t0 - 1,
            })
        );

        // Corrupted signature byte -> BadSignature.
        let mut bad_sig = sig;
        bad_sig[flip_idx] ^= 0x01;
        prop_assert_eq!(
            lineage.verify_at(&vk1, &msg, &bad_sig, t0),
            Err(LifecycleError::BadSignature)
        );

        // Tampered message -> BadSignature.
        let mut tampered_msg = msg;
        tampered_msg[0] ^= 0xFF;
        prop_assert_eq!(
            lineage.verify_at(&vk1, &tampered_msg, &sig, t0),
            Err(LifecycleError::BadSignature)
        );
    }

    #[test]
    fn prop_generation_lookup_and_chain_links_exact(
        count in 1usize..=6,
        t0 in 1u64..=100,
        overlap in 0u64..=50,
    ) {
        let mut lineage = KeyLineage::new();
        for i in 0..count {
            let mut seed = [0u8; 32];
            seed[0] = u8::try_from(i + 1).unwrap();
            let (_, vk) = keypair(seed);
            if i == 0 {
                prop_assert_eq!(lineage.enroll(vk, t0), Ok(1));
            } else {
                let at = t0 + u64::try_from(i).unwrap() * 10;
                prop_assert_eq!(
                    lineage.rotate(vk, at, overlap),
                    Ok(u64::try_from(i + 1).unwrap())
                );
            }
        }

        prop_assert_eq!(lineage.len(), count);
        prop_assert_eq!(lineage.generation(0), None);
        prop_assert_eq!(lineage.generation(u64::try_from(count + 1).unwrap()), None);

        for i in 1..=count {
            let g_num = u64::try_from(i).unwrap();
            let rec = lineage.generation(g_num).unwrap();
            prop_assert_eq!(rec.generation, g_num);
            prop_assert_eq!(rec.supersedes, if i == 1 { None } else { Some(g_num - 1) });
            prop_assert_eq!(rec.superseded_by, if i == count { None } else { Some(g_num + 1) });
        }
    }
}

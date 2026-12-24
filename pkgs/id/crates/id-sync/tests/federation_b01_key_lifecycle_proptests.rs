//! Property-based tests for `federation::slices::b01_key_lifecycle` (B01).
//!
//! Covers key lineage enrollment, monotonic rotation, overlap-window
//! boundaries, historical attribution preservation, saturating arithmetic
//! at `u64::MAX`, and signature/unknown-key error paths.

use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::federation::slices::b01_key_lifecycle::{
    Attribution, KeyLineage, LifecycleError,
};
use proptest::prelude::*;

fn make_key(seed: [u8; 32]) -> (SigningKey, [u8; 32]) {
    let sk = SigningKey::from_bytes(&seed);
    let vk = sk.verifying_key().to_bytes();
    (sk, vk)
}

fn distinct_seed(mut seed: [u8; 32], bump: u8) -> [u8; 32] {
    seed[0] = seed[0].wrapping_add(bump);
    seed
}

proptest! {
    #[test]
    fn prop_enroll_sets_gen_one_and_rejects_second_enroll(
        seed1 in any::<[u8; 32]>(),
        seed2 in any::<[u8; 32]>(),
        t1 in any::<u64>(),
        t2 in any::<u64>(),
    ) {
        let (_, vk1) = make_key(seed1);
        let (_, vk2) = make_key(seed2);
        let mut lineage = KeyLineage::new();

        let gen1 = lineage.enroll(vk1, t1);
        prop_assert_eq!(gen1, Ok(1));
        prop_assert_eq!(lineage.generations().len(), 1);

        let cur = lineage.current();
        prop_assert!(cur.is_some());
        if let Some(g) = cur {
            prop_assert_eq!(g.generation, 1);
            prop_assert_eq!(g.verifying_key, vk1);
            prop_assert_eq!(g.valid_from, t1);
            prop_assert_eq!(g.valid_until, None);
            prop_assert_eq!(g.supersedes, None);
            prop_assert_eq!(g.superseded_by, None);
            let fp = g.fingerprint();
            prop_assert_eq!(fp.len(), 64);
            prop_assert!(fp.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
        }

        prop_assert_eq!(lineage.enroll(vk2, t2), Err(LifecycleError::AlreadyEnrolled));
        prop_assert_eq!(lineage.generations().len(), 1);
    }

    #[test]
    fn prop_rotate_before_enroll_fails_and_preserves_empty_lineage(
        seed in any::<[u8; 32]>(),
        at in any::<u64>(),
        overlap in any::<u64>(),
    ) {
        let (_, vk) = make_key(seed);
        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.rotate(vk, at, overlap), Err(LifecycleError::NotEnrolled));
        prop_assert!(lineage.current().is_none());
        prop_assert!(lineage.generations().is_empty());
    }

    #[test]
    fn prop_non_monotonic_rotation_and_duplicate_key_rejected(
        seed1 in any::<[u8; 32]>(),
        t1 in 1u64..=1_000_000u64,
        back in 0u64..=1_000_000u64,
        forward in 1u64..=10_000u64,
        overlap in 0u64..=10_000u64,
    ) {
        let (_, vk1) = make_key(seed1);
        let (_, vk2) = make_key(distinct_seed(seed1, 1));
        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.enroll(vk1, t1), Ok(1));

        let bad_at = t1.saturating_sub(back);
        prop_assert_eq!(
            lineage.rotate(vk2, bad_at, overlap),
            Err(LifecycleError::NonMonotonicRotation {
                current_from: t1,
                at: bad_at,
            })
        );
        prop_assert_eq!(
            lineage.rotate(vk1, t1 + forward, overlap),
            Err(LifecycleError::DuplicateKey)
        );
        prop_assert_eq!(lineage.generations().len(), 1);
        if let Some(g) = lineage.current() {
            prop_assert_eq!(g.valid_until, None);
            prop_assert_eq!(g.superseded_by, None);
        }
    }

    #[test]
    fn prop_rotation_overlap_boundary_and_historical_attribution_preserved(
        seed1 in any::<[u8; 32]>(),
        t1 in 1u64..=1_000_000u64,
        d1 in 1u64..=10_000u64,
        d2 in 1u64..=10_000u64,
        overlap1 in 0u64..=10_000u64,
        overlap2 in 0u64..=10_000u64,
        msg in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        let (sk1, vk1) = make_key(seed1);
        let (sk2, vk2) = make_key(distinct_seed(seed1, 1));
        let (sk3, vk3) = make_key(distinct_seed(seed1, 2));
        prop_assume!(vk1 != vk2 && vk2 != vk3 && vk1 != vk3);

        let t2 = t1 + d1;
        let t3 = t2 + d2;
        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.enroll(vk1, t1), Ok(1));
        prop_assert_eq!(lineage.rotate(vk2, t2, overlap1), Ok(2));
        prop_assert_eq!(lineage.rotate(vk3, t3, overlap2), Ok(3));

        let gens = lineage.generations();
        prop_assert_eq!(gens.len(), 3);
        prop_assert_eq!(gens[0].superseded_by, Some(2));
        prop_assert_eq!(gens[1].supersedes, Some(1));
        prop_assert_eq!(gens[1].superseded_by, Some(3));
        prop_assert_eq!(gens[2].supersedes, Some(2));
        prop_assert_eq!(gens[2].superseded_by, None);

        let sig1 = sk1.sign(&msg).to_bytes();
        let sig2 = sk2.sign(&msg).to_bytes();
        let sig3 = sk3.sign(&msg).to_bytes();

        // Historical event under gen 1 still verifies after two later rotations.
        prop_assert_eq!(
            lineage.verify_at(&vk1, &msg, &sig1, t1),
            Ok(Attribution {
                generation: 1,
                fingerprint: gens[0].fingerprint(),
            })
        );
        // Before valid_from is rejected.
        prop_assert_eq!(
            lineage.verify_at(&vk1, &msg, &sig1, t1 - 1),
            Err(LifecycleError::KeyNotValidAtTime {
                generation: 1,
                at: t1 - 1,
            })
        );
        // Exact end of overlap window is exclusive.
        let end1 = t2 + overlap1;
        if overlap1 > 0 {
            prop_assert!(lineage.verify_at(&vk1, &msg, &sig1, end1 - 1).is_ok());
        }
        prop_assert_eq!(
            lineage.verify_at(&vk1, &msg, &sig1, end1),
            Err(LifecycleError::KeyNotValidAtTime {
                generation: 1,
                at: end1,
            })
        );

        prop_assert_eq!(
            lineage.verify_at(&vk2, &msg, &sig2, t2),
            Ok(Attribution {
                generation: 2,
                fingerprint: gens[1].fingerprint(),
            })
        );
        prop_assert_eq!(
            lineage.verify_at(&vk3, &msg, &sig3, t3),
            Ok(Attribution {
                generation: 3,
                fingerprint: gens[2].fingerprint(),
            })
        );
    }

    #[test]
    fn prop_overlap_saturating_add_at_u64_max_never_overflows(
        seed1 in any::<[u8; 32]>(),
        offset in 2u64..=1000u64,
        overlap in 1000u64..=u64::MAX,
    ) {
        let (_, vk1) = make_key(seed1);
        let (_, vk2) = make_key(distinct_seed(seed1, 1));
        prop_assume!(vk1 != vk2);

        let t1 = u64::MAX - offset;
        let t2 = t1 + 1;
        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.enroll(vk1, t1), Ok(1));
        prop_assert_eq!(lineage.rotate(vk2, t2, overlap), Ok(2));

        let gens = lineage.generations();
        prop_assert_eq!(gens[0].valid_until, Some(u64::MAX));
        prop_assert!(gens[0].covers(u64::MAX - 1));
        prop_assert!(!gens[0].covers(u64::MAX));
        prop_assert!(gens[1].covers(u64::MAX));
    }

    #[test]
    fn prop_unknown_key_and_tampered_signature_or_message_rejected(
        seed1 in any::<[u8; 32]>(),
        t1 in 0u64..=1_000_000u64,
        msg in prop::collection::vec(any::<u8>(), 0..=128),
        flip_idx in 0usize..64usize,
        flip_bit in 0u8..8u8,
    ) {
        let (sk1, vk1) = make_key(seed1);
        let (_, vk_unknown) = make_key(distinct_seed(seed1, 1));
        prop_assume!(vk1 != vk_unknown);

        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.enroll(vk1, t1), Ok(1));

        let sig = sk1.sign(&msg).to_bytes();
        prop_assert_eq!(
            lineage.verify_at(&vk_unknown, &msg, &sig, t1),
            Err(LifecycleError::UnknownKey)
        );

        let mut bad_sig = sig;
        bad_sig[flip_idx] ^= 1u8 << flip_bit;
        prop_assert_eq!(
            lineage.verify_at(&vk1, &msg, &bad_sig, t1),
            Err(LifecycleError::BadSignature)
        );

        let mut bad_msg = msg;
        bad_msg.push(0xA5);
        prop_assert_eq!(
            lineage.verify_at(&vk1, &bad_msg, &sig, t1),
            Err(LifecycleError::BadSignature)
        );
    }

    #[test]
    fn prop_error_display_non_empty(
        current_from in any::<u64>(),
        at in any::<u64>(),
        generation in 1u64..=100u64,
    ) {
        let errors = [
            LifecycleError::AlreadyEnrolled,
            LifecycleError::NotEnrolled,
            LifecycleError::DuplicateKey,
            LifecycleError::NonMonotonicRotation { current_from, at },
            LifecycleError::UnknownKey,
            LifecycleError::KeyNotValidAtTime { generation, at },
            LifecycleError::BadSignature,
        ];
        for err in errors {
            prop_assert!(!format!("{err}").is_empty(), "condition must hold");
        }
    }
}

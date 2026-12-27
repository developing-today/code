//! Property-based invariants for `id_sync::federation::slices::b01_key_lifecycle`
//! (Refs #10183, #9110, #4406).
//!
//! Strictly additive integration test suite with zero unwrap, expect, or panic
//! calls. Covers enrollment and rotation error guards, multi-rotation lineage
//! chain integrity, permanent historical attribution across rotations, half-open
//! overlap boundaries (including zero overlap and `u64::MAX` saturation),
//! `verify_at` error precedence, and `KeyLineageSnapshot` observability invariants.

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b01_key_lifecycle::{
    Attribution, KeyLineage, LifecycleError,
};
use proptest::prelude::*;

fn seed_to_key(seed: [u8; 32]) -> (SigningKey, [u8; 32]) {
    let sk = SigningKey::from_bytes(&seed);
    let vk = sk.verifying_key().to_bytes();
    (sk, vk)
}

fn indexed_seed(base: [u8; 32], idx: u8) -> [u8; 32] {
    let mut s = base;
    s[0] = s[0].wrapping_add(idx);
    s[1] ^= idx.wrapping_mul(37);
    s
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_enroll_and_rotate_error_guards(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        enroll_at in 10u64..10_000,
        back_delta in 0u64..10,
        overlap in 0u64..1_000,
    ) {
        let (_, vk_a) = seed_to_key(seed_a);
        let (_, vk_b) = seed_to_key(seed_b);
        prop_assume!(vk_a != vk_b);

        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.rotate(vk_a, enroll_at, overlap), Err(LifecycleError::NotEnrolled));
        prop_assert_eq!(lineage.enroll(vk_a, enroll_at), Ok(1));
        prop_assert_eq!(lineage.enroll(vk_b, enroll_at.saturating_add(1)), Err(LifecycleError::AlreadyEnrolled));

        let bad_at = enroll_at.saturating_sub(back_delta);
        prop_assert_eq!(
            lineage.rotate(vk_b, bad_at, overlap),
            Err(LifecycleError::NonMonotonicRotation {
                current_from: enroll_at,
                at: bad_at,
            })
        );
        prop_assert_eq!(lineage.len(), 1);

        prop_assert_eq!(
            lineage.rotate(vk_a, enroll_at.saturating_add(1), overlap),
            Err(LifecycleError::DuplicateKey)
        );
        prop_assert_eq!(lineage.len(), 1);
    }

    #[test]
    fn prop_multi_rotation_lineage_chain_integrity(
        base_seed in any::<[u8; 32]>(),
        enroll_at in 0u64..1_000,
        steps in prop::collection::vec((1u64..500, 0u64..500), 1..=8),
    ) {
        let mut lineage = KeyLineage::new();
        let (_, vk0) = seed_to_key(indexed_seed(base_seed, 0));
        prop_assert_eq!(lineage.enroll(vk0, enroll_at), Ok(1));

        let mut now = enroll_at;
        let mut expected_len = 1usize;
        for (i, (dt, overlap)) in steps.into_iter().enumerate() {
            now = now.saturating_add(dt);
            let idx = u8::try_from(i.saturating_add(1)).unwrap_or(u8::MAX);
            let (_, vk) = seed_to_key(indexed_seed(base_seed, idx));
            if lineage.generations().iter().any(|g| g.verifying_key == vk) {
                continue;
            }
            expected_len = expected_len.saturating_add(1);
            let expected_gen = u64::try_from(expected_len).unwrap_or(u64::MAX);
            prop_assert_eq!(lineage.rotate(vk, now, overlap), Ok(expected_gen));
        }

        prop_assert_eq!(lineage.len(), expected_len);
        prop_assert_eq!(lineage.generation(0), None);
        let past_end = u64::try_from(expected_len.saturating_add(1)).unwrap_or(u64::MAX);
        prop_assert_eq!(lineage.generation(past_end), None);

        for g_num in 1..=expected_len {
            let gen_u64 = u64::try_from(g_num).unwrap_or(u64::MAX);
            let rec = lineage.generation(gen_u64);
            prop_assert!(rec.is_some());
            if let Some(rec) = rec {
                prop_assert_eq!(rec.generation, gen_u64);
                prop_assert_eq!(rec.is_current(), g_num == expected_len);
                prop_assert_eq!(
                    rec.supersedes,
                    if g_num > 1 { Some(gen_u64.saturating_sub(1)) } else { None }
                );
                prop_assert_eq!(
                    rec.superseded_by,
                    if g_num < expected_len { Some(gen_u64.saturating_add(1)) } else { None }
                );
                let fp = rec.fingerprint();
                prop_assert_eq!(fp.len(), 64);
                prop_assert!(fp.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
            }
        }
    }

    #[test]
    fn prop_historical_signatures_verify_forever_across_rotations(
        base_seed in any::<[u8; 32]>(),
        msg in prop::collection::vec(any::<u8>(), 0..=64),
        enroll_at in 10u64..1_000,
        sign_offset in 0u64..50,
        extra_rotations in prop::collection::vec((1u64..200, 0u64..100), 1..=5),
    ) {
        let (sk1, vk1) = seed_to_key(indexed_seed(base_seed, 0));
        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.enroll(vk1, enroll_at), Ok(1));

        let sign_at = enroll_at.saturating_add(sign_offset);
        let sig1 = sk1.sign(&msg).to_bytes();
        let expected_fp = lineage.generation(1).map(|g| g.fingerprint());

        let mut now = sign_at.saturating_add(1);
        for (i, (dt, overlap)) in extra_rotations.into_iter().enumerate() {
            now = now.saturating_add(dt);
            let idx = u8::try_from(i.saturating_add(1)).unwrap_or(u8::MAX);
            let (_, vk) = seed_to_key(indexed_seed(base_seed, idx));
            if lineage.generations().iter().any(|g| g.verifying_key == vk) {
                continue;
            }
            prop_assert!(lineage.rotate(vk, now, overlap).is_ok());

            // Historical event from generation 1 keeps verifying with identical attribution.
            let verified = lineage.verify_at(&vk1, &msg, &sig1, sign_at);
            if let Some(ref fp) = expected_fp {
                prop_assert_eq!(
                    verified,
                    Ok(Attribution {
                        generation: 1,
                        fingerprint: fp.clone(),
                    })
                );
            }
        }

        // Past generation 1's valid_until, new signatures under vk1 are refused.
        if let Some(g1) = lineage.generation(1)
            && let Some(until) = g1.valid_until
        {
            prop_assert_eq!(
                lineage.verify_at(&vk1, &msg, &sig1, until),
                Err(LifecycleError::KeyNotValidAtTime {
                    generation: 1,
                    at: until,
                })
            );
        }
    }

    #[test]
    fn prop_overlap_window_exact_half_open_boundaries(
        seed1 in any::<[u8; 32]>(),
        seed2 in any::<[u8; 32]>(),
        msg in prop::collection::vec(any::<u8>(), 1..=32),
        enroll_at in 10u64..10_000,
        step in 1u64..1_000,
        overlap in 1u64..1_000,
    ) {
        let (sk1, vk1) = seed_to_key(seed1);
        let (sk2, vk2) = seed_to_key(seed2);
        prop_assume!(vk1 != vk2);

        let rot_at = enroll_at.saturating_add(step);
        let until = rot_at.saturating_add(overlap);

        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.enroll(vk1, enroll_at), Ok(1));
        prop_assert_eq!(lineage.rotate(vk2, rot_at, overlap), Ok(2));

        let sig1 = sk1.sign(&msg).to_bytes();
        let sig2 = sk2.sign(&msg).to_bytes();

        // At rot_at: both generations verify.
        prop_assert!(lineage.verify_at(&vk1, &msg, &sig1, rot_at).is_ok());
        prop_assert!(lineage.verify_at(&vk2, &msg, &sig2, rot_at).is_ok());

        // Before rot_at: gen 2 is not yet valid.
        let before_rot = rot_at.saturating_sub(1);
        prop_assert_eq!(
            lineage.verify_at(&vk2, &msg, &sig2, before_rot),
            Err(LifecycleError::KeyNotValidAtTime {
                generation: 2,
                at: before_rot,
            })
        );

        // At until - 1: gen 1 still verifies with 1 second remaining.
        let last_valid = until.saturating_sub(1);
        prop_assert!(lineage.verify_at(&vk1, &msg, &sig1, last_valid).is_ok());
        if let Some(g1) = lineage.generation(1) {
            prop_assert!(!g1.is_expired_at(last_valid));
            prop_assert_eq!(g1.remaining_validity_at(last_valid), Some(1));
            prop_assert!(g1.is_expired_at(until));
            prop_assert_eq!(g1.remaining_validity_at(until), Some(0));
        }

        // At until: gen 1 is expired, gen 2 verifies.
        prop_assert_eq!(
            lineage.verify_at(&vk1, &msg, &sig1, until),
            Err(LifecycleError::KeyNotValidAtTime {
                generation: 1,
                at: until,
            })
        );
        prop_assert!(lineage.verify_at(&vk2, &msg, &sig2, until).is_ok());
    }

    #[test]
    fn prop_zero_overlap_closes_outgoing_immediately_at_rotation(
        seed1 in any::<[u8; 32]>(),
        seed2 in any::<[u8; 32]>(),
        enroll_at in 10u64..10_000,
        step in 1u64..1_000,
    ) {
        let (sk1, vk1) = seed_to_key(seed1);
        let (sk2, vk2) = seed_to_key(seed2);
        prop_assume!(vk1 != vk2);

        let rot_at = enroll_at.saturating_add(step);
        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.enroll(vk1, enroll_at), Ok(1));
        prop_assert_eq!(lineage.rotate(vk2, rot_at, 0), Ok(2));

        let msg = b"zero-overlap";
        let sig1 = sk1.sign(msg).to_bytes();
        let sig2 = sk2.sign(msg).to_bytes();

        prop_assert!(lineage.verify_at(&vk1, msg, &sig1, rot_at.saturating_sub(1)).is_ok());
        prop_assert_eq!(
            lineage.verify_at(&vk1, msg, &sig1, rot_at),
            Err(LifecycleError::KeyNotValidAtTime {
                generation: 1,
                at: rot_at,
            })
        );
        prop_assert!(lineage.verify_at(&vk2, msg, &sig2, rot_at).is_ok());
        prop_assert_eq!(lineage.active_generations_at(rot_at), vec![2]);
    }

    #[test]
    fn prop_verify_at_error_precedence_unknown_before_window_before_signature(
        seed1 in any::<[u8; 32]>(),
        unknown_seed in any::<[u8; 32]>(),
        enroll_at in 10u64..10_000,
        sig_idx in 0usize..64,
    ) {
        let (sk1, vk1) = seed_to_key(seed1);
        let (_, vk_unknown) = seed_to_key(unknown_seed);
        prop_assume!(vk1 != vk_unknown);

        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.enroll(vk1, enroll_at), Ok(1));

        let msg = b"precedence";
        let mut bad_sig = sk1.sign(msg).to_bytes();
        if let Some(b) = bad_sig.get_mut(sig_idx) {
            *b ^= 0x01;
        }

        // 1. UnknownKey beats out-of-window time and bad signature.
        prop_assert_eq!(
            lineage.verify_at(&vk_unknown, msg, &bad_sig, 0),
            Err(LifecycleError::UnknownKey)
        );

        // 2. KeyNotValidAtTime beats bad signature.
        let before = enroll_at.saturating_sub(1);
        prop_assert_eq!(
            lineage.verify_at(&vk1, msg, &bad_sig, before),
            Err(LifecycleError::KeyNotValidAtTime {
                generation: 1,
                at: before,
            })
        );

        // 3. In-window with corrupted signature returns BadSignature.
        prop_assert_eq!(
            lineage.verify_at(&vk1, msg, &bad_sig, enroll_at),
            Err(LifecycleError::BadSignature)
        );
    }

    #[test]
    fn prop_overlap_saturation_at_u64_max_never_panics(
        seed1 in any::<[u8; 32]>(),
        seed2 in any::<[u8; 32]>(),
        back in 2u64..1_000,
        overlap in 1_000u64..u64::MAX,
    ) {
        let (_, vk1) = seed_to_key(seed1);
        let (_, vk2) = seed_to_key(seed2);
        prop_assume!(vk1 != vk2);

        let enroll_at = u64::MAX.saturating_sub(back);
        let rot_at = enroll_at.saturating_add(1);
        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.enroll(vk1, enroll_at), Ok(1));
        prop_assert_eq!(lineage.rotate(vk2, rot_at, overlap), Ok(2));

        if let Some(g1) = lineage.generation(1) {
            prop_assert_eq!(g1.valid_until, Some(u64::MAX));
            prop_assert!(g1.is_expired_at(u64::MAX));
            prop_assert_eq!(g1.remaining_validity_at(u64::MAX), Some(0));
            prop_assert!(g1.covers(u64::MAX.saturating_sub(1)));
        }
    }

    #[test]
    fn prop_snapshot_at_accounting_and_next_expiry_invariants(
        base_seed in any::<[u8; 32]>(),
        enroll_at in 0u64..200,
        steps in prop::collection::vec((1u64..100, 0u64..200), 0..=8),
        query_at in 0u64..1_500,
    ) {
        let mut lineage = KeyLineage::new();
        let (_, vk0) = seed_to_key(indexed_seed(base_seed, 0));
        prop_assert_eq!(lineage.enroll(vk0, enroll_at), Ok(1));

        let mut now = enroll_at;
        for (i, (dt, overlap)) in steps.into_iter().enumerate() {
            now = now.saturating_add(dt);
            let idx = u8::try_from(i.saturating_add(1)).unwrap_or(u8::MAX);
            let (_, vk) = seed_to_key(indexed_seed(base_seed, idx));
            if lineage.generations().iter().any(|g| g.verifying_key == vk) {
                continue;
            }
            prop_assert!(lineage.rotate(vk, now, overlap).is_ok());
        }

        let snap = lineage.snapshot_at(query_at);
        let active_gens = lineage.active_generations_at(query_at);
        let expected_next_expiry = lineage
            .generations()
            .iter()
            .filter_map(|g| g.valid_until)
            .filter(|&u| u > query_at)
            .min();

        prop_assert_eq!(snap.total_generations, lineage.len());
        prop_assert_eq!(snap.current_generation, lineage.current().map(|g| g.generation));
        prop_assert_eq!(snap.active_at_count, active_gens.len());
        prop_assert!(snap.overlapping_count <= snap.active_at_count);
        prop_assert_eq!(snap.in_overlap_window, snap.overlapping_count > 0);
        prop_assert!(snap.active_at_count + snap.expired_count <= snap.total_generations);
        prop_assert_eq!(snap.next_expiry, expected_next_expiry);
    }
}

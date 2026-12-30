//! Property-based audit tests for `federation::slices::b01_key_lifecycle`
//! (Refs #10183, Refs #4406).
//!
//! Verifies empty-lineage guards, enrollment and monotonic rotation errors,
//! generation lineage links, overlap-window boundaries, historical signature
//! attribution persistence, saturating arithmetic at `u64::MAX`, and
//! `KeyLineageSnapshot` observability invariants.

use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::federation::slices::b01_key_lifecycle::{
    Attribution, KeyLineage, KeyLineageSnapshot, LifecycleError,
};
use proptest::prelude::*;

fn make_key(seed: [u8; 32]) -> (SigningKey, [u8; 32]) {
    let sk = SigningKey::from_bytes(&seed);
    let vk = sk.verifying_key().to_bytes();
    (sk, vk)
}

fn bumped_seed(mut seed: [u8; 32], bump: u8) -> [u8; 32] {
    if let Some(first) = seed.first_mut() {
        *first = first.wrapping_add(bump);
    }
    seed
}

proptest! {
    #[test]
    fn prop_empty_lineage_rejects_rotate_and_verify_with_zero_snapshot(
        seed in any::<[u8; 32]>(),
        at in any::<u64>(),
        overlap in any::<u64>(),
        gen_query in any::<u64>(),
        msg in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let (sk, vk) = make_key(seed);
        let sig = sk.sign(&msg).to_bytes();
        let mut lineage = KeyLineage::new();

        prop_assert!(lineage.is_empty());
        prop_assert_eq!(lineage.len(), 0);
        prop_assert!(lineage.current().is_none());
        prop_assert!(lineage.generation(0).is_none());
        prop_assert!(lineage.generation(gen_query).is_none());
        prop_assert!(lineage.active_generations_at(at).is_empty());
        prop_assert_eq!(
            lineage.snapshot_at(at),
            KeyLineageSnapshot {
                total_generations: 0,
                current_generation: None,
                active_at_count: 0,
                overlapping_count: 0,
                expired_count: 0,
                in_overlap_window: false,
                next_expiry: None,
            }
        );
        prop_assert_eq!(
            lineage.verify_at(&vk, &msg, &sig, at),
            Err(LifecycleError::UnknownKey)
        );
        prop_assert_eq!(
            lineage.rotate(vk, at, overlap),
            Err(LifecycleError::NotEnrolled)
        );
    }

    #[test]
    fn prop_enroll_and_duplicate_or_non_monotonic_errors(
        seed1 in any::<[u8; 32]>(),
        t0 in 1u64..100_000u64,
        back_delta in 0u64..100_000u64,
        fwd_delta in 1u64..10_000u64,
        overlap in 0u64..10_000u64,
    ) {
        let (_, vk1) = make_key(seed1);
        let (_, vk2) = make_key(bumped_seed(seed1, 1));
        let mut lineage = KeyLineage::new();

        prop_assert_eq!(lineage.enroll(vk1, t0), Ok(1));
        prop_assert_eq!(lineage.enroll(vk2, t0), Err(LifecycleError::AlreadyEnrolled));

        let non_monotonic = t0.saturating_sub(back_delta);
        prop_assert_eq!(
            lineage.rotate(vk2, non_monotonic, overlap),
            Err(LifecycleError::NonMonotonicRotation {
                current_from: t0,
                at: non_monotonic,
            })
        );

        let later = t0.saturating_add(fwd_delta);
        prop_assert_eq!(
            lineage.rotate(vk1, later, overlap),
            Err(LifecycleError::DuplicateKey)
        );
        prop_assert_eq!(lineage.len(), 1);
    }

    #[test]
    fn prop_rotation_chain_links_and_overlap_boundaries(
        seed in any::<[u8; 32]>(),
        t0 in 0u64..100_000u64,
        step in 1u64..50_000u64,
        overlap in 0u64..50_000u64,
        probe in 0u64..220_000u64,
    ) {
        let (_, vk1) = make_key(seed);
        let (_, vk2) = make_key(bumped_seed(seed, 1));
        let t1 = t0.saturating_add(step);
        let expiry = t1.saturating_add(overlap);

        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.enroll(vk1, t0), Ok(1));
        prop_assert_eq!(lineage.rotate(vk2, t1, overlap), Ok(2));

        let g1 = lineage.generation(1);
        let g2 = lineage.generation(2);
        prop_assert!(g1.is_some());
        prop_assert!(g2.is_some());

        if let (Some(g1), Some(g2)) = (g1, g2) {
            prop_assert_eq!(g1.generation, 1);
            prop_assert_eq!(g1.supersedes, None);
            prop_assert_eq!(g1.superseded_by, Some(2));
            prop_assert_eq!(g1.valid_until, Some(expiry));
            prop_assert!(!g1.is_current());
            prop_assert_eq!(g1.covers(probe), probe >= t0 && probe < expiry);
            prop_assert_eq!(g1.is_expired_at(probe), probe >= expiry);
            prop_assert_eq!(g1.remaining_validity_at(probe), Some(expiry.saturating_sub(probe)));

            prop_assert_eq!(g2.generation, 2);
            prop_assert_eq!(g2.supersedes, Some(1));
            prop_assert_eq!(g2.superseded_by, None);
            prop_assert_eq!(g2.valid_until, None);
            prop_assert!(g2.is_current());
            prop_assert!(!g2.is_expired_at(probe));
            prop_assert_eq!(g2.remaining_validity_at(probe), None);
            prop_assert_eq!(g2.covers(probe), probe >= t1);
        }
    }

    #[test]
    fn prop_historical_attribution_persists_after_later_rotations(
        seed in any::<[u8; 32]>(),
        t0 in 0u64..10_000u64,
        sign_offset in 0u64..5_000u64,
        extra_gap in 1u64..5_000u64,
        step2 in 1u64..5_000u64,
        msg in prop::collection::vec(any::<u8>(), 0..96),
        flip_idx in 0usize..64usize,
    ) {
        let (sk1, vk1) = make_key(seed);
        let (_, vk2) = make_key(bumped_seed(seed, 1));
        let (_, vk3) = make_key(bumped_seed(seed, 2));

        let t_sign = t0.saturating_add(sign_offset);
        let t1 = t_sign.saturating_add(extra_gap);
        let t2 = t1.saturating_add(step2);

        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.enroll(vk1, t0), Ok(1));
        prop_assert_eq!(lineage.rotate(vk2, t1, 0), Ok(2));
        prop_assert_eq!(lineage.rotate(vk3, t2, 0), Ok(3));

        let sig1 = sk1.sign(&msg).to_bytes();
        let expected_fp = lineage
            .generation(1)
            .map_or_else(String::new, |g| g.fingerprint());
        prop_assert_eq!(expected_fp.len(), 64);
        prop_assert!(expected_fp.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));

        prop_assert_eq!(
            lineage.verify_at(&vk1, &msg, &sig1, t_sign),
            Ok(Attribution {
                generation: 1,
                fingerprint: expected_fp,
            })
        );
        prop_assert_eq!(
            lineage.verify_at(&vk1, &msg, &sig1, t1),
            Err(LifecycleError::KeyNotValidAtTime {
                generation: 1,
                at: t1,
            })
        );

        let mut bad_sig = sig1;
        if let Some(byte) = bad_sig.get_mut(flip_idx) {
            *byte ^= 0x01;
        }
        prop_assert_eq!(
            lineage.verify_at(&vk1, &msg, &bad_sig, t_sign),
            Err(LifecycleError::BadSignature)
        );
    }

    #[test]
    fn prop_saturating_overlap_at_u64_max_never_wraps(
        seed in any::<[u8; 32]>(),
        back in 1u64..10_000u64,
        overlap in any::<u64>(),
    ) {
        let (_, vk1) = make_key(seed);
        let (_, vk2) = make_key(bumped_seed(seed, 1));
        let t0 = u64::MAX.saturating_sub(back);

        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.enroll(vk1, t0), Ok(1));
        prop_assert_eq!(lineage.rotate(vk2, u64::MAX, overlap), Ok(2));

        if let Some(g1) = lineage.generation(1) {
            prop_assert_eq!(g1.valid_until, Some(u64::MAX));
            prop_assert!(!g1.covers(u64::MAX));
            prop_assert!(g1.is_expired_at(u64::MAX));
            prop_assert_eq!(g1.remaining_validity_at(u64::MAX), Some(0));
            prop_assert!(g1.covers(t0));
        } else {
            prop_assert!(false, "generation 1 missing");
        }
    }

    #[test]
    fn prop_snapshot_counts_match_active_and_expired_generations(
        seed in any::<[u8; 32]>(),
        t0 in 0u64..10_000u64,
        steps in prop::collection::vec((1u64..2_000u64, 0u64..2_000u64), 0..4),
        probe in 0u64..25_000u64,
    ) {
        let (_, vk1) = make_key(seed);
        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.enroll(vk1, t0), Ok(1));

        let mut cur_t = t0;
        for (idx, (step, overlap)) in steps.into_iter().enumerate() {
            let bump = u8::try_from(idx.saturating_add(1)).unwrap_or(1);
            let (_, vk) = make_key(bumped_seed(seed, bump));
            cur_t = cur_t.saturating_add(step);
            let expected_gen = u64::try_from(idx.saturating_add(2)).unwrap_or(2);
            prop_assert_eq!(lineage.rotate(vk, cur_t, overlap), Ok(expected_gen));
        }

        let snap = lineage.snapshot_at(probe);
        let active = lineage.active_generations_at(probe);
        prop_assert_eq!(snap.total_generations, lineage.len());
        prop_assert_eq!(snap.current_generation, lineage.current().map(|g| g.generation));
        prop_assert_eq!(snap.active_at_count, active.len());
        prop_assert_eq!(snap.in_overlap_window, snap.overlapping_count > 0);
        prop_assert!(snap.overlapping_count <= snap.active_at_count);
        if let Some(next_exp) = snap.next_expiry {
            prop_assert!(next_exp > probe);
        }
    }

    #[test]
    fn prop_lifecycle_error_display_is_non_empty(
        a in any::<u64>(),
        b in any::<u64>(),
    ) {
        let errs = [
            LifecycleError::AlreadyEnrolled,
            LifecycleError::NotEnrolled,
            LifecycleError::DuplicateKey,
            LifecycleError::NonMonotonicRotation {
                current_from: a,
                at: b,
            },
            LifecycleError::UnknownKey,
            LifecycleError::KeyNotValidAtTime {
                generation: a,
                at: b,
            },
            LifecycleError::BadSignature,
        ];
        for err in errs {
            let text = format!("{err}");
            prop_assert!(!text.is_empty());
            prop_assert!(text.is_ascii());
        }
    }
}

//! Property-based audit suite for `id-sync` slice B01 (`b01_key_lifecycle`).
//!
//! Covers enroll/rotate lineage chaining and error guards, preservation of
//! historical attribution across subsequent rotations, half-open overlap window
//! boundaries and strict signature rejection, `snapshot_at` and
//! `remaining_validity_at` observability invariants, and 1-based generation
//! lookup invariants (Refs #10183, #9110).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b01_key_lifecycle::{
    Attribution, KeyLineage, LifecycleError,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn enroll_rotate_chain_links_and_error_guards(
        seed1 in any::<[u8; 32]>(),
        seed2 in any::<[u8; 32]>(),
        seed3 in any::<[u8; 32]>(),
        t0 in 10u64..=100_000u64,
        dt1 in 1u64..=10_000u64,
        dt2 in 1u64..=10_000u64,
        overlap1 in 0u64..=5_000u64,
        overlap2 in 0u64..=5_000u64,
        back_delta in 0u64..=10u64,
    ) {
        let k1 = SigningKey::from_bytes(&seed1).verifying_key().to_bytes();
        let k2 = SigningKey::from_bytes(&seed2).verifying_key().to_bytes();
        let k3 = SigningKey::from_bytes(&seed3).verifying_key().to_bytes();
        prop_assume!(k1 != k2 && k2 != k3 && k1 != k3);

        let mut lineage = KeyLineage::new();
        prop_assert!(lineage.is_empty());
        prop_assert_eq!(lineage.len(), 0);
        prop_assert_eq!(lineage.current(), None);

        // Rotating before enrollment fails with NotEnrolled.
        let not_enrolled = lineage.rotate(k1, t0, overlap1);
        prop_assert_eq!(&not_enrolled, &Err(LifecycleError::NotEnrolled));
        if let Err(err) = not_enrolled {
            prop_assert!(!err.to_string().is_empty());
        }

        // Enroll generation 1.
        prop_assert_eq!(lineage.enroll(k1, t0), Ok(1));
        prop_assert_eq!(lineage.enroll(k2, t0), Err(LifecycleError::AlreadyEnrolled));

        // Non-monotonic rotation (at <= t0) fails without mutating lineage.
        let bad_at = t0.saturating_sub(back_delta);
        prop_assert_eq!(
            lineage.rotate(k2, bad_at, overlap1),
            Err(LifecycleError::NonMonotonicRotation {
                current_from: t0,
                at: bad_at,
            })
        );
        prop_assert_eq!(lineage.len(), 1);

        // Duplicate key fails.
        let t1 = t0.saturating_add(dt1);
        prop_assert_eq!(lineage.rotate(k1, t1, overlap1), Err(LifecycleError::DuplicateKey));
        prop_assert_eq!(lineage.len(), 1);

        // Valid rotations 1 -> 2 -> 3.
        prop_assert_eq!(lineage.rotate(k2, t1, overlap1), Ok(2));
        let t2 = t1.saturating_add(dt2);
        prop_assert_eq!(lineage.rotate(k3, t2, overlap2), Ok(3));
        prop_assert_eq!(lineage.len(), 3);

        let gens = lineage.generations();
        prop_assert_eq!(gens[0].generation, 1);
        prop_assert_eq!(gens[0].supersedes, None);
        prop_assert_eq!(gens[0].superseded_by, Some(2));
        prop_assert_eq!(gens[0].valid_until, Some(t1.saturating_add(overlap1)));

        prop_assert_eq!(gens[1].generation, 2);
        prop_assert_eq!(gens[1].supersedes, Some(1));
        prop_assert_eq!(gens[1].superseded_by, Some(3));
        prop_assert_eq!(gens[1].valid_until, Some(t2.saturating_add(overlap2)));

        prop_assert_eq!(gens[2].generation, 3);
        prop_assert_eq!(gens[2].supersedes, Some(2));
        prop_assert_eq!(gens[2].superseded_by, None);
        prop_assert_eq!(gens[2].valid_until, None);

        for g in gens {
            let fp = g.fingerprint();
            prop_assert_eq!(fp.len(), 64);
            prop_assert!(fp.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
        }
    }

    #[test]
    fn historical_attribution_survives_subsequent_rotations(
        seed1 in any::<[u8; 32]>(),
        seed2 in any::<[u8; 32]>(),
        seed3 in any::<[u8; 32]>(),
        t0 in 100u64..=100_000u64,
        sign_offset in 0u64..=500u64,
        rot_extra in 1u64..=500u64,
        overlap1 in 0u64..=500u64,
        overlap2 in 0u64..=500u64,
        msg in prop::collection::vec(any::<u8>(), 1..=64),
    ) {
        let sk1 = SigningKey::from_bytes(&seed1);
        let sk2 = SigningKey::from_bytes(&seed2);
        let sk3 = SigningKey::from_bytes(&seed3);
        let k1 = sk1.verifying_key().to_bytes();
        let k2 = sk2.verifying_key().to_bytes();
        let k3 = sk3.verifying_key().to_bytes();
        prop_assume!(k1 != k2 && k2 != k3 && k1 != k3);

        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.enroll(k1, t0), Ok(1));

        let t_sign = t0.saturating_add(sign_offset);
        let sig1 = sk1.sign(&msg).to_bytes();
        let expected_fp = lineage.generation(1).map(|g| g.fingerprint()).unwrap_or_default();

        // Rotate twice after t_sign.
        let t1 = t_sign.saturating_add(rot_extra);
        prop_assert_eq!(lineage.rotate(k2, t1, overlap1), Ok(2));
        let t2 = t1.saturating_add(rot_extra);
        prop_assert_eq!(lineage.rotate(k3, t2, overlap2), Ok(3));

        // Historical event signed during gen 1 still verifies and attributes to gen 1.
        prop_assert_eq!(
            lineage.verify_at(&k1, &msg, &sig1, t_sign),
            Ok(Attribution {
                generation: 1,
                fingerprint: expected_fp,
            })
        );

        // New event signed by gen 1 at or after its overlap close is rejected.
        let closed_at = t1.saturating_add(overlap1);
        prop_assert_eq!(
            lineage.verify_at(&k1, &msg, &sig1, closed_at),
            Err(LifecycleError::KeyNotValidAtTime {
                generation: 1,
                at: closed_at,
            })
        );
    }

    #[test]
    fn overlap_window_half_open_bounds_and_bad_signature(
        seed1 in any::<[u8; 32]>(),
        seed2 in any::<[u8; 32]>(),
        unknown_seed in any::<[u8; 32]>(),
        t0 in 10u64..=100_000u64,
        dt in 1u64..=5_000u64,
        overlap in 1u64..=5_000u64,
        msg in prop::collection::vec(any::<u8>(), 1..=64),
        flip_idx in 0usize..64usize,
        flip_mask in 1u8..=u8::MAX,
    ) {
        let sk1 = SigningKey::from_bytes(&seed1);
        let sk2 = SigningKey::from_bytes(&seed2);
        let sk_unk = SigningKey::from_bytes(&unknown_seed);
        let k1 = sk1.verifying_key().to_bytes();
        let k2 = sk2.verifying_key().to_bytes();
        let k_unk = sk_unk.verifying_key().to_bytes();
        prop_assume!(k1 != k2 && k_unk != k1 && k_unk != k2);

        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.enroll(k1, t0), Ok(1));
        let t1 = t0.saturating_add(dt);
        prop_assert_eq!(lineage.rotate(k2, t1, overlap), Ok(2));

        let sig1 = sk1.sign(&msg).to_bytes();
        let sig2 = sk2.sign(&msg).to_bytes();
        let sig_unk = sk_unk.sign(&msg).to_bytes();

        // Unknown key is always rejected with UnknownKey.
        prop_assert_eq!(
            lineage.verify_at(&k_unk, &msg, &sig_unk, t1),
            Err(LifecycleError::UnknownKey)
        );

        // Before enrollment -> KeyNotValidAtTime.
        let before = t0 - 1;
        prop_assert_eq!(
            lineage.verify_at(&k1, &msg, &sig1, before),
            Err(LifecycleError::KeyNotValidAtTime {
                generation: 1,
                at: before,
            })
        );

        // At last inclusive second of overlap [t1, t1 + overlap): both keys verify.
        let last_overlap = t1.saturating_add(overlap) - 1;
        prop_assert!(lineage.verify_at(&k1, &msg, &sig1, last_overlap).is_ok());
        prop_assert!(lineage.verify_at(&k2, &msg, &sig2, last_overlap).is_ok());
        prop_assert_eq!(lineage.active_generations_at(last_overlap), vec![1, 2]);

        // At exact exclusive boundary t1 + overlap: gen 1 closed, gen 2 active.
        let end_overlap = t1.saturating_add(overlap);
        prop_assert_eq!(
            lineage.verify_at(&k1, &msg, &sig1, end_overlap),
            Err(LifecycleError::KeyNotValidAtTime {
                generation: 1,
                at: end_overlap,
            })
        );
        prop_assert!(lineage.verify_at(&k2, &msg, &sig2, end_overlap).is_ok());
        prop_assert_eq!(lineage.active_generations_at(end_overlap), vec![2]);

        // Flipping any bit of a valid signature during a covered window -> BadSignature.
        let mut tampered = sig2;
        tampered[flip_idx] ^= flip_mask;
        prop_assert_eq!(
            lineage.verify_at(&k2, &msg, &tampered, end_overlap),
            Err(LifecycleError::BadSignature)
        );
    }

    #[test]
    fn snapshot_at_and_remaining_validity_invariants(
        t0 in 10u64..=10_000u64,
        rotations in prop::collection::vec((1u64..=1_000u64, 0u64..=2_000u64), 1..=5),
        probe in 0u64..=20_000u64,
    ) {
        let mut lineage = KeyLineage::new();
        let mut cur_t = t0;
        let k0 = [1u8; 32];
        prop_assert_eq!(lineage.enroll(k0, cur_t), Ok(1));

        for (idx, (dt, overlap)) in rotations.iter().copied().enumerate() {
            cur_t = cur_t.saturating_add(dt);
            let mut key = [0u8; 32];
            key[0] = u8::try_from(idx + 2).unwrap_or(2);
            prop_assert!(lineage.rotate(key, cur_t, overlap).is_ok());
        }

        let snap = lineage.snapshot_at(probe);
        let active = lineage.active_generations_at(probe);
        prop_assert_eq!(snap.total_generations, lineage.len());
        prop_assert_eq!(
            snap.current_generation,
            u64::try_from(lineage.len()).ok()
        );
        prop_assert_eq!(snap.active_at_count, active.len());
        prop_assert_eq!(snap.in_overlap_window, snap.overlapping_count > 0);
        prop_assert!(snap.overlapping_count <= snap.active_at_count);
        prop_assert!(snap.active_at_count.saturating_add(snap.expired_count) <= snap.total_generations);

        let expected_next_expiry = lineage
            .generations()
            .iter()
            .filter_map(|g| g.valid_until)
            .filter(|&u| u > probe)
            .min();
        prop_assert_eq!(snap.next_expiry, expected_next_expiry);

        for g in lineage.generations() {
            prop_assert_eq!(
                g.remaining_validity_at(probe),
                g.valid_until.map(|u| u.saturating_sub(probe))
            );
            prop_assert_eq!(
                g.is_expired_at(probe),
                g.valid_until.is_some_and(|u| probe >= u)
            );
        }
    }

    #[test]
    fn generation_lookup_and_current_invariants(
        t0 in 1u64..=10_000u64,
        count in 1usize..=6usize,
        step in 1u64..=500u64,
        overlap in 0u64..=500u64,
    ) {
        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.generation(0), None);
        prop_assert_eq!(lineage.generation(1), None);

        let mut cur_t = t0;
        for i in 1..=count {
            let mut key = [0u8; 32];
            key[0] = u8::try_from(i).unwrap_or(1);
            if i == 1 {
                prop_assert_eq!(lineage.enroll(key, cur_t), Ok(1));
            } else {
                cur_t = cur_t.saturating_add(step);
                prop_assert_eq!(
                    lineage.rotate(key, cur_t, overlap),
                    Ok(u64::try_from(i).unwrap_or(1))
                );
            }
        }

        prop_assert_eq!(lineage.generation(0), None);
        for i in 1..=count {
            let gnum = u64::try_from(i).unwrap_or(1);
            let rec = lineage.generation(gnum);
            prop_assert!(rec.is_some());
            if let Some(g) = rec {
                prop_assert_eq!(g.generation, gnum);
                prop_assert_eq!(g.is_current(), i == count);
            }
        }
        prop_assert_eq!(
            lineage.generation(u64::try_from(count + 1).unwrap_or(u64::MAX)),
            None
        );
        prop_assert_eq!(
            lineage.current().map(|g| g.generation),
            u64::try_from(count).ok()
        );
    }
}

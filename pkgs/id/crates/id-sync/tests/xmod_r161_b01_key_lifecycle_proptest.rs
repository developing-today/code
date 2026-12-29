//! Property-based tests for `federation::slices::b01_key_lifecycle` (Refs #10183).
//!
//! Covers key-generation enrollment, monotonic rotation chains, historical
//! verification and attribution preservation across rotations, error-path
//! atomicity, observability snapshot consistency, and `u64::MAX` saturation
//! boundaries.

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b01_key_lifecycle::{
    Attribution, KeyLineage, LifecycleError,
};
use proptest::prelude::*;

fn signing_key_from_seed(seed: [u8; 32]) -> SigningKey {
    SigningKey::from_bytes(&seed)
}

fn distinct_seed(base: [u8; 32], step: u8) -> [u8; 32] {
    let mut s = base;
    s[0] = s[0].wrapping_add(step);
    s[1] = s[1].wrapping_add(step.wrapping_mul(37));
    s[31] ^= step.wrapping_mul(19);
    s
}

fn expected_hex(bytes: &[u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for b in bytes {
        let _ = std::fmt::Write::write_fmt(&mut out, format_args!("{b:02x}"));
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn enroll_once_and_fingerprint_is_64_lowercase_hex(
        seed1 in any::<[u8; 32]>(),
        seed2 in any::<[u8; 32]>(),
        t0 in any::<u64>(),
        t1 in any::<u64>(),
    ) {
        let k1 = signing_key_from_seed(seed1).verifying_key().to_bytes();
        let k2 = signing_key_from_seed(seed2).verifying_key().to_bytes();

        let mut lineage = KeyLineage::new();
        prop_assert!(lineage.is_empty());
        prop_assert_eq!(lineage.len(), 0);
        prop_assert_eq!(lineage.current(), None);
        prop_assert_eq!(lineage.generation(0), None);
        prop_assert_eq!(lineage.generation(1), None);

        prop_assert_eq!(lineage.enroll(k1, t0), Ok(1));
        prop_assert!(!lineage.is_empty());
        prop_assert_eq!(lineage.len(), 1);

        let before = lineage.clone();
        prop_assert_eq!(lineage.enroll(k2, t1), Err(LifecycleError::AlreadyEnrolled));
        prop_assert_eq!(&lineage, &before);

        let current = lineage.current();
        prop_assert!(current.is_some());
        if let Some(g1) = current {
            prop_assert_eq!(g1.generation, 1);
            prop_assert_eq!(g1.verifying_key, k1);
            prop_assert_eq!(g1.valid_from, t0);
            prop_assert_eq!(g1.valid_until, None);
            prop_assert_eq!(g1.supersedes, None);
            prop_assert_eq!(g1.superseded_by, None);
            prop_assert!(g1.is_current());
            prop_assert!(!g1.is_expired_at(t0));
            prop_assert!(!g1.is_expired_at(u64::MAX));
            prop_assert_eq!(g1.remaining_validity_at(t0), None);
            prop_assert!(g1.covers(t0));
            if t0 > 0 {
                prop_assert!(!g1.covers(t0 - 1));
            }
            let fp = g1.fingerprint();
            prop_assert_eq!(fp.len(), 64);
            prop_assert!(fp.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
            prop_assert_eq!(fp, expected_hex(&k1));
        }
    }

    #[test]
    fn rotation_chain_preserves_historical_verification_and_attribution(
        base_seed in any::<[u8; 32]>(),
        t0 in 10u64..10_000,
        deltas in prop::collection::vec(1u64..500, 1..=4),
        overlaps in prop::collection::vec(0u64..300, 4..=4),
        msg in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        let mut keys = Vec::with_capacity(deltas.len() + 1);
        for idx in 0..=deltas.len() {
            let idx_u8 = u8::try_from(idx).unwrap_or(0);
            keys.push(signing_key_from_seed(distinct_seed(base_seed, idx_u8)));
        }

        // Ensure all derived verifying keys are distinct.
        for i in 0..keys.len() {
            for j in (i + 1)..keys.len() {
                prop_assume!(keys[i].verifying_key().to_bytes() != keys[j].verifying_key().to_bytes());
            }
        }

        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.enroll(keys[0].verifying_key().to_bytes(), t0), Ok(1));

        let mut cur_t = t0;
        let mut signed_events: Vec<(usize, u64, [u8; 64])> = Vec::new();
        let sig0 = keys[0].sign(&msg).to_bytes();
        signed_events.push((0, t0, sig0));

        for (step, delta) in deltas.iter().enumerate() {
            cur_t = cur_t.saturating_add(*delta);
            let overlap = overlaps[step];
            let next_key = &keys[step + 1];
            let expected_gen = u64::try_from(step + 2).unwrap_or(u64::MAX);
            prop_assert_eq!(
                lineage.rotate(next_key.verifying_key().to_bytes(), cur_t, overlap),
                Ok(expected_gen)
            );
            let sig = next_key.sign(&msg).to_bytes();
            signed_events.push((step + 1, cur_t, sig));
        }

        prop_assert_eq!(lineage.len(), keys.len());

        // Check structural lineage linkage invariants.
        let gens = lineage.generations();
        for (i, g) in gens.iter().enumerate() {
            let expected_gen = u64::try_from(i + 1).unwrap_or(u64::MAX);
            prop_assert_eq!(g.generation, expected_gen);
            prop_assert_eq!(lineage.generation(expected_gen), Some(g));
            if i == 0 {
                prop_assert_eq!(g.supersedes, None);
            } else {
                prop_assert_eq!(g.supersedes, Some(expected_gen - 1));
            }
            if i + 1 == gens.len() {
                prop_assert_eq!(g.superseded_by, None);
                prop_assert!(g.is_current());
            } else {
                prop_assert_eq!(g.superseded_by, Some(expected_gen + 1));
                prop_assert!(!g.is_current());
            }
        }

        // Every historical event verifies with its original generation and fingerprint.
        for (idx, sign_time, sig) in &signed_events {
            let vk = keys[*idx].verifying_key().to_bytes();
            let expected_gen = u64::try_from(*idx + 1).unwrap_or(u64::MAX);
            prop_assert_eq!(
                lineage.verify_at(&vk, &msg, sig, *sign_time),
                Ok(Attribution {
                    generation: expected_gen,
                    fingerprint: expected_hex(&vk),
                })
            );
            // Before valid_from must fail with KeyNotValidAtTime.
            let before_from = gens[*idx].valid_from - 1;
            prop_assert_eq!(
                lineage.verify_at(&vk, &msg, sig, before_from),
                Err(LifecycleError::KeyNotValidAtTime {
                    generation: expected_gen,
                    at: before_from,
                })
            );
            // At valid_until (if bounded) must fail with KeyNotValidAtTime.
            if let Some(until) = gens[*idx].valid_until {
                prop_assert_eq!(
                    lineage.verify_at(&vk, &msg, sig, until),
                    Err(LifecycleError::KeyNotValidAtTime {
                        generation: expected_gen,
                        at: until,
                    })
                );
            }
        }
    }

    #[test]
    fn rotate_rejects_non_monotonic_and_duplicate_keys_without_mutation(
        seed1 in any::<[u8; 32]>(),
        seed2 in any::<[u8; 32]>(),
        t0 in 10u64..10_000,
        back_offset in 0u64..=10,
        delta in 1u64..1_000,
        overlap in 0u64..500,
    ) {
        let k1 = signing_key_from_seed(seed1).verifying_key().to_bytes();
        let k2 = signing_key_from_seed(seed2).verifying_key().to_bytes();
        prop_assume!(k1 != k2);

        let mut empty = KeyLineage::new();
        prop_assert_eq!(empty.rotate(k1, t0, overlap), Err(LifecycleError::NotEnrolled));
        prop_assert!(empty.is_empty());

        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.enroll(k1, t0), Ok(1));

        // Non-monotonic rotation (at <= t0) must fail without mutating.
        let bad_at = t0 - back_offset;
        let snap_before = lineage.clone();
        prop_assert_eq!(
            lineage.rotate(k2, bad_at, overlap),
            Err(LifecycleError::NonMonotonicRotation {
                current_from: t0,
                at: bad_at,
            })
        );
        prop_assert_eq!(lineage.clone(), snap_before.clone());

        // Duplicate key rotation must fail without mutating.
        let good_at = t0 + delta;
        prop_assert_eq!(
            lineage.rotate(k1, good_at, overlap),
            Err(LifecycleError::DuplicateKey)
        );
        prop_assert_eq!(&lineage, &snap_before);
    }

    #[test]
    fn verify_at_rejects_unknown_key_and_tampered_message_or_signature(
        seed1 in any::<[u8; 32]>(),
        seed2 in any::<[u8; 32]>(),
        t0 in 0u64..10_000,
        dt in 0u64..1_000,
        msg in prop::collection::vec(any::<u8>(), 1..128),
        msg_flip_idx in any::<prop::sample::Index>(),
        sig_flip_idx in 0usize..64,
        flip_mask in 1u8..=u8::MAX,
    ) {
        let sk1 = signing_key_from_seed(seed1);
        let sk2 = signing_key_from_seed(seed2);
        let vk1 = sk1.verifying_key().to_bytes();
        let vk2 = sk2.verifying_key().to_bytes();
        prop_assume!(vk1 != vk2);

        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.enroll(vk1, t0), Ok(1));

        let at = t0 + dt;
        let sig1 = sk1.sign(&msg).to_bytes();
        let sig2 = sk2.sign(&msg).to_bytes();

        // Unknown key is rejected before signature check.
        prop_assert_eq!(
            lineage.verify_at(&vk2, &msg, &sig2, at),
            Err(LifecycleError::UnknownKey)
        );

        // Tampered message fails with BadSignature.
        let mut tampered_msg = msg.clone();
        let m_idx = msg_flip_idx.index(tampered_msg.len());
        tampered_msg[m_idx] ^= flip_mask;
        prop_assert_eq!(
            lineage.verify_at(&vk1, &tampered_msg, &sig1, at),
            Err(LifecycleError::BadSignature)
        );

        // Tampered signature fails with BadSignature.
        let mut tampered_sig = sig1;
        tampered_sig[sig_flip_idx] ^= flip_mask;
        prop_assert_eq!(
            lineage.verify_at(&vk1, &msg, &tampered_sig, at),
            Err(LifecycleError::BadSignature)
        );
    }

    #[test]
    fn snapshot_and_active_generations_consistent_across_timeline(
        base_seed in any::<[u8; 32]>(),
        t0 in 10u64..1_000,
        d1 in 1u64..300,
        d2 in 1u64..300,
        o1 in 0u64..400,
        o2 in 0u64..400,
        query_offset in 0u64..1_500,
    ) {
        let k1 = signing_key_from_seed(distinct_seed(base_seed, 0)).verifying_key().to_bytes();
        let k2 = signing_key_from_seed(distinct_seed(base_seed, 1)).verifying_key().to_bytes();
        let k3 = signing_key_from_seed(distinct_seed(base_seed, 2)).verifying_key().to_bytes();
        prop_assume!(k1 != k2 && k1 != k3 && k2 != k3);

        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.enroll(k1, t0), Ok(1));
        prop_assert_eq!(lineage.rotate(k2, t0 + d1, o1), Ok(2));
        prop_assert_eq!(lineage.rotate(k3, t0 + d1 + d2, o2), Ok(3));

        let q = query_offset;
        let active = lineage.active_generations_at(q);
        let snap = lineage.snapshot_at(q);

        prop_assert_eq!(snap.total_generations, 3);
        prop_assert_eq!(snap.current_generation, Some(3));
        prop_assert_eq!(snap.active_at_count, active.len());
        prop_assert_eq!(snap.in_overlap_window, snap.overlapping_count > 0);
        prop_assert!(snap.active_at_count + snap.expired_count <= snap.total_generations);

        let expected_next_expiry = lineage
            .generations()
            .iter()
            .filter_map(|g| g.valid_until.filter(|u| *u > q))
            .min();
        prop_assert_eq!(snap.next_expiry, expected_next_expiry);

        for g in lineage.generations() {
            prop_assert_eq!(
                g.remaining_validity_at(q),
                g.valid_until.map(|u| u.saturating_sub(q))
            );
            prop_assert_eq!(
                g.is_expired_at(q),
                g.valid_until.is_some_and(|u| q >= u)
            );
            prop_assert_eq!(active.contains(&g.generation), g.covers(q));
        }
    }

    #[test]
    fn saturation_boundary_at_u64_max_does_not_panic(
        seed1 in any::<[u8; 32]>(),
        seed2 in any::<[u8; 32]>(),
        t0 in 0u64..(u64::MAX - 1),
        overlap in any::<u64>(),
    ) {
        let k1 = signing_key_from_seed(seed1).verifying_key().to_bytes();
        let k2 = signing_key_from_seed(seed2).verifying_key().to_bytes();
        prop_assume!(k1 != k2);

        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.enroll(k1, t0), Ok(1));
        prop_assert_eq!(lineage.rotate(k2, u64::MAX, overlap), Ok(2));

        if let Some(g1) = lineage.generation(1) {
            prop_assert_eq!(g1.valid_until, Some(u64::MAX));
            prop_assert!(!g1.covers(u64::MAX));
            prop_assert!(g1.is_expired_at(u64::MAX));
            prop_assert_eq!(g1.remaining_validity_at(u64::MAX), Some(0));
        }
        prop_assert_eq!(lineage.generation(0), None);
        prop_assert_eq!(lineage.generation(u64::MAX), None);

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
                at: u64::MAX,
            },
            LifecycleError::BadSignature,
        ];
        for err in errors {
            prop_assert!(!err.to_string().is_empty());
        }
    }
}

//! Round-2 property-based audit tests for [`id_sync::federation::slices::b01_key_lifecycle`].
//!
//! Focuses on complementary invariants across multi-generation lineages and
//! point-in-time observability:
//! - `snapshot_at` and `active_generations_at` accounting under cascading overlaps
//! - `remaining_validity_at` and `is_expired_at` monotonicity
//! - Historical Ed25519 attribution preservation across arbitrary rotation chains
//! - `u64::MAX` overlap saturation and boundary safety
//! - Exact error precedence (`UnknownKey` -> `KeyNotValidAtTime` -> `BadSignature`)
//! - 1-based generation lookup, doubly-linked chain integrity, and atomic failed mutations

use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::federation::slices::b01_key_lifecycle::{
    Attribution, Generation, KeyLineage, LifecycleError, LogicalTime,
};
use proptest::prelude::*;

fn expected_hex_fingerprint(bytes: &[u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for b in bytes {
        let _ = std::fmt::Write::write_fmt(&mut out, format_args!("{b:02x}"));
    }
    out
}

fn build_unique_signing_keys(seeds: &[[u8; 32]]) -> Vec<SigningKey> {
    let mut keys = Vec::with_capacity(seeds.len());
    let mut seen = std::collections::HashSet::with_capacity(seeds.len());
    for seed in seeds {
        let sk = SigningKey::from_bytes(seed);
        let vk = sk.verifying_key().to_bytes();
        if seen.insert(vk) {
            keys.push(sk);
        }
    }
    keys
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `snapshot_at` and `active_generations_at` maintain exact partition counts,
    /// oldest-first ordering, and `next_expiry` even when earlier generations have
    /// longer overlap windows than later generations (cascading overlaps).
    #[test]
    fn prop_snapshot_at_accounting_under_cascading_overlaps(
        seeds in proptest::collection::vec(any::<[u8; 32]>(), 2..=6),
        t0 in 0_u64..10_000,
        deltas in proptest::collection::vec(1_u64..500, 1..=5),
        overlaps in proptest::collection::vec(0_u64..2_000, 1..=5),
        probe_offset in 0_u64..4_000,
    ) {
        let keys = build_unique_signing_keys(&seeds);
        prop_assume!(keys.len() >= 2);

        let steps = (keys.len() - 1).min(deltas.len()).min(overlaps.len());
        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.enroll(keys[0].verifying_key().to_bytes(), t0), Ok(1));

        let mut now = t0;
        for i in 0..steps {
            now = now.saturating_add(deltas[i]);
            let expected_gen = u64::try_from(i + 2).unwrap_or(u64::MAX);
            prop_assert_eq!(
                lineage.rotate(keys[i + 1].verifying_key().to_bytes(), now, overlaps[i]),
                Ok(expected_gen)
            );
        }

        let probe = t0.saturating_add(probe_offset);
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

        // Active generation numbers must be strictly increasing (oldest first).
        for pair in active.windows(2) {
            prop_assert!(pair[0] < pair[1]);
        }

        // Verify exact next_expiry matches minimum valid_until > probe.
        let expected_next_expiry = lineage
            .generations()
            .iter()
            .filter_map(|g| g.valid_until)
            .filter(|&until| until > probe)
            .min();
        prop_assert_eq!(snap.next_expiry, expected_next_expiry);

        // Partition check: no generation is simultaneously active and expired.
        let mut not_yet_valid = 0_usize;
        for g in lineage.generations() {
            prop_assert!(!(g.covers(probe) && g.is_expired_at(probe)));
            if probe < g.valid_from {
                not_yet_valid += 1;
            }
        }
        prop_assert_eq!(
            snap.active_at_count + snap.expired_count + not_yet_valid,
            snap.total_generations
        );
    }

    /// `remaining_validity_at` is monotonically non-increasing, reaches `Some(0)`
    /// iff `is_expired_at` is true, and is always `None` for the current generation.
    #[test]
    fn prop_remaining_validity_and_expiry_monotonicity(
        k1 in any::<[u8; 32]>(),
        k2 in any::<[u8; 32]>(),
        t0 in 0_u64..100_000,
        dt in 1_u64..10_000,
        overlap in 0_u64..10_000,
        q1 in 0_u64..200_000,
        q2 in 0_u64..200_000,
    ) {
        prop_assume!(k1 != k2);
        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.enroll(k1, t0), Ok(1));
        prop_assert_eq!(lineage.rotate(k2, t0 + dt, overlap), Ok(2));

        let (lo, hi) = if q1 <= q2 { (q1, q2) } else { (q2, q1) };

        if let Some(g1) = lineage.generation(1) {
            prop_assert!(!g1.is_current());
            let rem_lo = g1.remaining_validity_at(lo);
            let rem_hi = g1.remaining_validity_at(hi);
            prop_assert!(rem_lo >= rem_hi);
            prop_assert_eq!(rem_lo == Some(0), g1.is_expired_at(lo));
            prop_assert_eq!(rem_hi == Some(0), g1.is_expired_at(hi));
            if g1.is_expired_at(lo) {
                prop_assert!(g1.is_expired_at(hi));
                prop_assert!(!g1.covers(lo));
            }
        } else {
            prop_assert!(false, "generation 1 must exist");
        }

        if let Some(g2) = lineage.generation(2) {
            prop_assert!(g2.is_current());
            prop_assert!(!g2.is_expired_at(lo));
            prop_assert!(!g2.is_expired_at(u64::MAX));
            prop_assert_eq!(g2.remaining_validity_at(lo), None);
            prop_assert_eq!(g2.remaining_validity_at(u64::MAX), None);
        } else {
            prop_assert!(false, "generation 2 must exist");
        }
    }

    /// Historical signatures produced by every prior generation retain exact
    /// attribution (generation number + lowercase hex fingerprint) after arbitrary
    /// later rotations, while timestamps outside each window are rejected.
    #[test]
    fn prop_historical_attribution_preserved_across_rotations(
        seeds in proptest::collection::vec(any::<[u8; 32]>(), 2..=5),
        t0 in 10_u64..5_000,
        step_deltas in proptest::collection::vec(2_u64..200, 1..=4),
        overlaps in proptest::collection::vec(1_u64..200, 1..=4),
        payload in proptest::collection::vec(any::<u8>(), 0..=64),
    ) {
        let keys = build_unique_signing_keys(&seeds);
        prop_assume!(keys.len() >= 2);
        let rotations = (keys.len() - 1).min(step_deltas.len()).min(overlaps.len());

        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.enroll(keys[0].verifying_key().to_bytes(), t0), Ok(1));

        let mut times = vec![t0];
        let mut cur = t0;
        for i in 0..rotations {
            cur += step_deltas[i];
            times.push(cur);
            let expected_gen = u64::try_from(i + 2).unwrap_or(u64::MAX);
            prop_assert_eq!(
                lineage.rotate(keys[i + 1].verifying_key().to_bytes(), cur, overlaps[i]),
                Ok(expected_gen)
            );
        }

        for (idx, sk) in keys.iter().take(rotations + 1).enumerate() {
            let gen_num = u64::try_from(idx + 1).unwrap_or(u64::MAX);
            let vk = sk.verifying_key().to_bytes();
            let mut msg = payload.clone();
            msg.extend_from_slice(&gen_num.to_le_bytes());
            let sig = sk.sign(&msg).to_bytes();

            // Valid at the generation's own valid_from.
            let sign_time = times[idx];
            let expected_attr = Attribution {
                generation: gen_num,
                fingerprint: expected_hex_fingerprint(&vk),
            };
            prop_assert_eq!(
                lineage.verify_at(&vk, &msg, &sig, sign_time),
                Ok(expected_attr.clone())
            );

            // Rejected strictly before valid_from.
            prop_assert_eq!(
                lineage.verify_at(&vk, &msg, &sig, sign_time - 1),
                Err(LifecycleError::KeyNotValidAtTime {
                    generation: gen_num,
                    at: sign_time - 1,
                })
            );

            // For superseded generations, valid at valid_until - 1 and rejected at valid_until.
            if let Some(rec) = lineage.generation(gen_num) {
                if let Some(until) = rec.valid_until {
                    prop_assert_eq!(
                        lineage.verify_at(&vk, &msg, &sig, until - 1),
                        Ok(expected_attr)
                    );
                    prop_assert_eq!(
                        lineage.verify_at(&vk, &msg, &sig, until),
                        Err(LifecycleError::KeyNotValidAtTime {
                            generation: gen_num,
                            at: until,
                        })
                    );
                }
            }
        }
    }

    /// Near `u64::MAX`, overlap addition saturates safely to `Some(u64::MAX)`
    /// without panic, and rotating to `at == u64::MAX` blocks further rotations
    /// with `NonMonotonicRotation`.
    #[test]
    fn prop_u64_max_overlap_saturation_and_boundary_safety(
        k1 in any::<[u8; 32]>(),
        k2 in any::<[u8; 32]>(),
        k3 in any::<[u8; 32]>(),
        margin in 2_u64..1_000,
        overlap in 1_000_u64..=u64::MAX,
    ) {
        prop_assume!(k1 != k2 && k2 != k3 && k1 != k3);
        let t0 = u64::MAX - margin;
        let t1 = u64::MAX - 1;

        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.enroll(k1, t0), Ok(1));
        prop_assert_eq!(lineage.rotate(k2, t1, overlap), Ok(2));

        if let Some(g1) = lineage.generation(1) {
            prop_assert_eq!(g1.valid_until, Some(u64::MAX));
            prop_assert!(g1.covers(u64::MAX - 1));
            prop_assert!(!g1.covers(u64::MAX));
            prop_assert!(g1.is_expired_at(u64::MAX));
            prop_assert_eq!(g1.remaining_validity_at(u64::MAX), Some(0));
        }

        // Rotating at u64::MAX succeeds since u64::MAX > t1.
        prop_assert_eq!(lineage.rotate(k3, u64::MAX, overlap), Ok(3));
        if let Some(g3) = lineage.generation(3) {
            prop_assert!(g3.covers(u64::MAX));
            prop_assert!(!g3.is_expired_at(u64::MAX));
        }

        // No further rotation can be strictly greater than u64::MAX.
        let mut k4 = k3;
        k4[0] ^= 0xFF;
        if k4 != k1 && k4 != k2 {
            prop_assert_eq!(
                lineage.rotate(k4, u64::MAX, 0),
                Err(LifecycleError::NonMonotonicRotation {
                    current_from: u64::MAX,
                    at: u64::MAX,
                })
            );
        }
    }

    /// `verify_at` enforces strict error precedence: `UnknownKey` before
    /// `KeyNotValidAtTime`, and `KeyNotValidAtTime` before `BadSignature`.
    #[test]
    fn prop_verify_at_error_precedence_and_tamper_detection(
        s1 in any::<[u8; 32]>(),
        s2 in any::<[u8; 32]>(),
        unknown_vk in any::<[u8; 32]>(),
        t0 in 5_u64..10_000,
        dt in 1_u64..500,
        overlap in 0_u64..500,
        msg in proptest::collection::vec(any::<u8>(), 1..=64),
        flip_byte in any::<usize>(),
        flip_mask in 1_u8..=u8::MAX,
    ) {
        let sk1 = SigningKey::from_bytes(&s1);
        let sk2 = SigningKey::from_bytes(&s2);
        let vk1 = sk1.verifying_key().to_bytes();
        let vk2 = sk2.verifying_key().to_bytes();
        prop_assume!(vk1 != vk2 && unknown_vk != vk1 && unknown_vk != vk2);

        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.enroll(vk1, t0), Ok(1));
        prop_assert_eq!(lineage.rotate(vk2, t0 + dt, overlap), Ok(2));

        let garbage_sig = [0_u8; 64];

        // 1. Unknown key fails with UnknownKey regardless of time or signature.
        prop_assert_eq!(
            lineage.verify_at(&unknown_vk, &msg, &garbage_sig, t0),
            Err(LifecycleError::UnknownKey)
        );

        // 2. Out-of-window timestamp fails with KeyNotValidAtTime even with garbage signature.
        let expired_at: LogicalTime = t0 + dt + overlap;
        prop_assert_eq!(
            lineage.verify_at(&vk1, &msg, &garbage_sig, expired_at),
            Err(LifecycleError::KeyNotValidAtTime {
                generation: 1,
                at: expired_at,
            })
        );
        prop_assert_eq!(
            lineage.verify_at(&vk1, &msg, &garbage_sig, t0 - 1),
            Err(LifecycleError::KeyNotValidAtTime {
                generation: 1,
                at: t0 - 1,
            })
        );

        // 3. In-window valid signature passes; mutating either message or signature yields BadSignature.
        let valid_sig = sk1.sign(&msg).to_bytes();
        prop_assert!(lineage.verify_at(&vk1, &msg, &valid_sig, t0).is_ok());

        let mut tampered_msg = msg.clone();
        let msg_idx = flip_byte % tampered_msg.len();
        tampered_msg[msg_idx] ^= flip_mask;
        prop_assert_eq!(
            lineage.verify_at(&vk1, &tampered_msg, &valid_sig, t0),
            Err(LifecycleError::BadSignature)
        );

        let mut tampered_sig = valid_sig;
        tampered_sig[flip_byte % 64] ^= flip_mask;
        prop_assert_eq!(
            lineage.verify_at(&vk1, &msg, &tampered_sig, t0),
            Err(LifecycleError::BadSignature)
        );
    }

    /// 1-based generation lookup, doubly-linked `supersedes`/`superseded_by`
    /// pointers, duplicate-key rejection across historical generations, and
    /// atomicity of failed mutations hold for arbitrary lineages.
    #[test]
    fn prop_generation_lookup_chain_links_and_atomic_errors(
        seeds in proptest::collection::vec(any::<[u8; 32]>(), 2..=6),
        t0 in 1_u64..1_000,
        dt in 1_u64..100,
        overlap in 0_u64..100,
    ) {
        let keys = build_unique_signing_keys(&seeds);
        prop_assume!(keys.len() >= 2);

        let mut lineage = KeyLineage::new();
        let empty_before = lineage.clone();
        let err_not_enrolled = lineage.rotate(keys[0].verifying_key().to_bytes(), t0, overlap);
        prop_assert_eq!(err_not_enrolled, Err(LifecycleError::NotEnrolled));
        prop_assert_eq!(&lineage, &empty_before);

        prop_assert_eq!(lineage.enroll(keys[0].verifying_key().to_bytes(), t0), Ok(1));

        // Double enroll fails atomically.
        let after_enroll = lineage.clone();
        let err_double = lineage.enroll(keys[1].verifying_key().to_bytes(), t0 + 1);
        prop_assert_eq!(err_double, Err(LifecycleError::AlreadyEnrolled));
        prop_assert_eq!(&lineage, &after_enroll);

        let mut now = t0;
        for (idx, sk) in keys.iter().enumerate().skip(1) {
            now += dt;
            let expected_gen = u64::try_from(idx + 1).unwrap_or(u64::MAX);
            prop_assert_eq!(
                lineage.rotate(sk.verifying_key().to_bytes(), now, overlap),
                Ok(expected_gen)
            );
        }

        // Historical duplicate key (gen 1) is rejected atomically after multiple rotations.
        let before_dup = lineage.clone();
        let err_dup = lineage.rotate(keys[0].verifying_key().to_bytes(), now + dt, overlap);
        prop_assert_eq!(err_dup, Err(LifecycleError::DuplicateKey));
        prop_assert_eq!(&lineage, &before_dup);

        // Non-monotonic rotation fails atomically.
        let mut fresh = keys[0].verifying_key().to_bytes();
        fresh[0] ^= 0x5A;
        if lineage.generations().iter().all(|g| g.verifying_key != fresh) {
            let err_nm = lineage.rotate(fresh, now, overlap);
            prop_assert_eq!(
                err_nm,
                Err(LifecycleError::NonMonotonicRotation {
                    current_from: now,
                    at: now,
                })
            );
            prop_assert_eq!(&lineage, &before_dup);
        }

        // Verify 1-based lookup bounds and doubly-linked pointers.
        prop_assert_eq!(lineage.generation(0), None);
        let len_u64 = u64::try_from(lineage.len()).unwrap_or(u64::MAX);
        prop_assert_eq!(lineage.generation(len_u64.saturating_add(1)), None);
        prop_assert_eq!(lineage.generation(u64::MAX), None);

        let gens = lineage.generations();
        for (i, g) in gens.iter().enumerate() {
            let gnum: Generation = u64::try_from(i + 1).unwrap_or(u64::MAX);
            prop_assert_eq!(g.generation, gnum);
            prop_assert_eq!(lineage.generation(gnum), Some(g));
            prop_assert_eq!(g.supersedes, if i == 0 { None } else { Some(gnum - 1) });
            prop_assert_eq!(
                g.superseded_by,
                if i + 1 == gens.len() { None } else { Some(gnum + 1) }
            );
            if i > 0 {
                prop_assert!(g.valid_from > gens[i - 1].valid_from);
            }
        }

        // Every LifecycleError Display message is non-empty.
        let all_errors = [
            LifecycleError::AlreadyEnrolled,
            LifecycleError::NotEnrolled,
            LifecycleError::DuplicateKey,
            LifecycleError::NonMonotonicRotation { current_from: 10, at: 5 },
            LifecycleError::UnknownKey,
            LifecycleError::KeyNotValidAtTime { generation: 1, at: 0 },
            LifecycleError::BadSignature,
        ];
        for err in all_errors {
            prop_assert!(!err.to_string().is_empty());
        }
    }
}

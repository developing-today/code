//! Property-based tests for [`id_sync::federation::slices::b01_key_lifecycle`].
//!
//! Covers saturation boundaries on overlap windows, [`KeyLineageSnapshot`]
//! conservation, [`KeyGeneration`] expiry and remaining-validity bounds,
//! generation lookup edge cases, fingerprint formatting, and strict Ed25519
//! verification error paths across multi-rotation lineages.

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b01_key_lifecycle::{
    Attribution, KeyLineage, LifecycleError,
};
use proptest::prelude::*;

fn is_lower_hex_64(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn snapshot_conservation_and_remaining_validity_hold_across_rotations(
        seeds in prop::collection::btree_set(any::<[u8; 32]>(), 2..=5),
        base_time in 10_u64..=10_000_u64,
        deltas in prop::collection::vec(1_u64..=500_u64, 4),
        overlaps in prop::collection::vec(0_u64..=1_000_u64, 4),
        probe_offset in 0_u64..=3_000_u64,
    ) {
        let mut lineage = KeyLineage::new();
        prop_assert!(lineage.is_empty());
        prop_assert_eq!(lineage.generation(0), None);
        prop_assert_eq!(lineage.generation(1), None);

        let keys: Vec<SigningKey> = seeds
            .into_iter()
            .map(|seed| SigningKey::from_bytes(&seed))
            .collect();
        let Some((first, rest)) = keys.split_first() else {
            return Err(TestCaseError::fail("expected at least 2 keys"));
        };

        let mut cursor = base_time;
        let first_vk = first.verifying_key().to_bytes();
        prop_assert_eq!(lineage.enroll(first_vk, cursor), Ok(1));

        for ((idx, key), (delta, overlap)) in rest
            .iter()
            .enumerate()
            .zip(deltas.iter().copied().zip(overlaps.iter().copied()))
        {
            cursor = cursor.saturating_add(delta);
            let expected_gen = u64::try_from(idx)
                .map_err(|_| TestCaseError::fail("index overflow"))?
                .saturating_add(2);
            let vk = key.verifying_key().to_bytes();
            prop_assert_eq!(lineage.rotate(vk, cursor, overlap), Ok(expected_gen));
        }

        let total = lineage.len();
        prop_assert_eq!(total, keys.len());
        prop_assert_eq!(lineage.generation(0), None);
        let past_end = u64::try_from(total)
            .map_err(|_| TestCaseError::fail("len overflow"))?
            .saturating_add(1);
        prop_assert_eq!(lineage.generation(past_end), None);

        let probe_at = base_time.saturating_add(probe_offset);
        let active = lineage.active_generations_at(probe_at);
        let snap = lineage.snapshot_at(probe_at);

        prop_assert_eq!(snap.total_generations, total);
        prop_assert_eq!(snap.current_generation, Some(u64::try_from(total).unwrap_or(0)));
        prop_assert_eq!(snap.active_at_count, active.len());
        prop_assert_eq!(snap.in_overlap_window, snap.overlapping_count > 0);
        prop_assert!(snap.overlapping_count <= snap.active_at_count);

        let mut expected_next_expiry: Option<u64> = None;
        for (i, g) in lineage.generations().iter().enumerate() {
            let gen_num = u64::try_from(i)
                .map_err(|_| TestCaseError::fail("gen index overflow"))?
                .saturating_add(1);
            prop_assert_eq!(lineage.generation(gen_num), Some(g));
            prop_assert!(is_lower_hex_64(&g.fingerprint()));

            let is_last = i + 1 == total;
            prop_assert_eq!(g.is_current(), is_last);
            if is_last {
                prop_assert_eq!(g.remaining_validity_at(probe_at), None);
                prop_assert!(!g.is_expired_at(probe_at));
            } else if let Some(until) = g.valid_until {
                prop_assert_eq!(g.is_expired_at(probe_at), probe_at >= until);
                prop_assert_eq!(
                    g.remaining_validity_at(probe_at),
                    Some(until.saturating_sub(probe_at))
                );
                if until > probe_at {
                    expected_next_expiry = Some(
                        expected_next_expiry.map_or(until, |cur| cur.min(until)),
                    );
                }
            } else {
                return Err(TestCaseError::fail("superseded generation must have valid_until"));
            }
        }
        prop_assert_eq!(snap.next_expiry, expected_next_expiry);
    }

    #[test]
    fn rotation_saturates_overlap_and_enforces_error_paths(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        seed_c in any::<[u8; 32]>(),
        enroll_at in (u64::MAX - 500)..=(u64::MAX - 10),
        step in 1_u64..=9_u64,
        overlap in 100_u64..=10_000_u64,
        message in prop::collection::vec(any::<u8>(), 0..=48),
    ) {
        prop_assume!(seed_a != seed_b && seed_a != seed_c && seed_b != seed_c);

        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let key_c = SigningKey::from_bytes(&seed_c);
        let vk_a = key_a.verifying_key().to_bytes();
        let vk_b = key_b.verifying_key().to_bytes();
        let vk_c = key_c.verifying_key().to_bytes();

        let mut lineage = KeyLineage::new();
        prop_assert_eq!(
            lineage.rotate(vk_b, enroll_at, overlap),
            Err(LifecycleError::NotEnrolled)
        );
        prop_assert_eq!(lineage.enroll(vk_a, enroll_at), Ok(1));
        prop_assert_eq!(
            lineage.enroll(vk_b, enroll_at),
            Err(LifecycleError::AlreadyEnrolled)
        );
        prop_assert_eq!(
            lineage.rotate(vk_b, enroll_at, overlap),
            Err(LifecycleError::NonMonotonicRotation {
                current_from: enroll_at,
                at: enroll_at,
            })
        );
        let rotate_at = enroll_at.saturating_add(step);
        prop_assert_eq!(
            lineage.rotate(vk_a, rotate_at, overlap),
            Err(LifecycleError::DuplicateKey)
        );

        prop_assert_eq!(lineage.rotate(vk_b, rotate_at, overlap), Ok(2));
        let Some(g1) = lineage.generation(1) else {
            return Err(TestCaseError::fail("generation 1 missing after rotation"));
        };
        // Production sets valid_until = at.saturating_add(overlap)
        // (b01_key_lifecycle.rs:219); enroll_at/step/overlap ranges do not
        // always reach u64::MAX, so assert the saturating sum itself.
        prop_assert_eq!(g1.valid_until, Some(rotate_at.saturating_add(overlap)));
        prop_assert_eq!(g1.superseded_by, Some(2));
        prop_assert!(g1.covers(rotate_at));
        prop_assert!(!g1.covers(u64::MAX));

        let sig_a = key_a.sign(&message).to_bytes();
        let expected_attr = Attribution {
            generation: 1,
            fingerprint: g1.fingerprint(),
        };
        prop_assert_eq!(
            lineage.verify_at(&vk_a, &message, &sig_a, enroll_at),
            Ok(expected_attr)
        );
        prop_assert_eq!(
            lineage.verify_at(&vk_a, &message, &sig_a, enroll_at.saturating_sub(1)),
            Err(LifecycleError::KeyNotValidAtTime {
                generation: 1,
                at: enroll_at.saturating_sub(1),
            })
        );
        prop_assert_eq!(
            lineage.verify_at(&vk_a, &message, &sig_a, u64::MAX),
            Err(LifecycleError::KeyNotValidAtTime {
                generation: 1,
                at: u64::MAX,
            })
        );
        prop_assert_eq!(
            lineage.verify_at(&vk_c, &message, &sig_a, rotate_at),
            Err(LifecycleError::UnknownKey)
        );

        let mut bad_sig = sig_a;
        bad_sig[0] ^= 0x01;
        prop_assert_eq!(
            lineage.verify_at(&vk_a, &message, &bad_sig, enroll_at),
            Err(LifecycleError::BadSignature)
        );
    }
}

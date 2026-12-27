//! Property-based tests for `id_sync::federation::slices::b01_key_lifecycle` (Refs #10183).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b01_key_lifecycle::{
    KeyLineage, LifecycleError, LogicalTime,
};
use proptest::prelude::*;

fn distinct_keys(count: usize, base_seed: u8) -> Vec<SigningKey> {
    (0..count)
        .map(|idx| {
            let mut seed = [0u8; 32];
            seed[0] = base_seed.wrapping_add(idx as u8);
            seed[1] = (idx as u8).wrapping_mul(37).wrapping_add(11);
            seed[31] = base_seed ^ 0xA5;
            SigningKey::from_bytes(&seed)
        })
        .collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn enroll_rotate_monotonic_chain_and_snapshot_conservation(
        base_seed in any::<u8>(),
        enroll_at in 0u64..10_000,
        deltas in prop::collection::vec(1u64..500, 1..6),
        overlaps in prop::collection::vec(0u64..500, 1..6),
        probe_offset in 0u64..3_000,
    ) {
        let steps = deltas.len().min(overlaps.len());
        let keys = distinct_keys(steps + 1, base_seed);

        let mut lineage = KeyLineage::new();
        prop_assert!(lineage.is_empty());
        prop_assert_eq!(lineage.len(), 0);
        prop_assert!(lineage.current().is_none());

        let g1 = lineage.enroll(keys[0].verifying_key().to_bytes(), enroll_at).unwrap();
        prop_assert_eq!(g1, 1);

        let mut t = enroll_at;
        for i in 0..steps {
            t = t.saturating_add(deltas[i]);
            let g = lineage
                .rotate(keys[i + 1].verifying_key().to_bytes(), t, overlaps[i])
                .unwrap();
            prop_assert_eq!(g, (i + 2) as u64);
        }

        prop_assert_eq!(lineage.len(), steps + 1);
        prop_assert!(!lineage.is_empty());

        let gens = lineage.generations();
        for (idx, kg) in gens.iter().enumerate() {
            prop_assert_eq!(kg.generation, (idx + 1) as u64);
            prop_assert_eq!(kg.fingerprint().len(), 64);
            prop_assert!(kg.fingerprint().bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
            if idx == 0 {
                prop_assert_eq!(kg.supersedes, None);
            } else {
                prop_assert_eq!(kg.supersedes, Some(idx as u64));
            }
            if idx + 1 == gens.len() {
                prop_assert!(kg.is_current());
                prop_assert_eq!(kg.superseded_by, None);
                prop_assert_eq!(kg.valid_until, None);
            } else {
                prop_assert!(!kg.is_current());
                prop_assert_eq!(kg.superseded_by, Some((idx + 2) as u64));
                prop_assert!(kg.valid_until.is_some());
            }
        }

        let probe = enroll_at.saturating_add(probe_offset);
        let active = lineage.active_generations_at(probe);
        let snap = lineage.snapshot_at(probe);

        prop_assert_eq!(snap.total_generations, gens.len());
        prop_assert_eq!(snap.current_generation, Some(gens.len() as u64));
        prop_assert_eq!(snap.active_at_count, active.len());
        // Production defines the overlap window as "a superseded
        // generation still covers `at`" (`overlapping_count > 0`), not
        // "more than one generation is active": a superseded generation
        // covers the probe even before its successor's window opens.
        let expected_overlapping = gens
            .iter()
            .filter(|g| g.superseded_by.is_some() && g.covers(probe))
            .count();
        prop_assert_eq!(snap.overlapping_count, expected_overlapping);
        prop_assert_eq!(snap.in_overlap_window, expected_overlapping > 0);

        let expected_expired = gens.iter().filter(|g| g.is_expired_at(probe)).count();
        prop_assert_eq!(snap.expired_count, expected_expired);

        for kg in gens {
            if let Some(rem) = kg.remaining_validity_at(probe) {
                if let Some(until) = kg.valid_until {
                    prop_assert_eq!(rem, until.saturating_sub(probe));
                }
            } else {
                prop_assert!(kg.valid_until.is_none());
            }
        }
    }

    #[test]
    fn verify_at_attributes_historical_and_overlap_windows_and_rejects_tampering(
        base_seed in any::<u8>(),
        enroll_at in 10u64..5_000,
        rot_delta in 1u64..1_000,
        overlap in 1u64..1_000,
        msg in prop::collection::vec(any::<u8>(), 1..64),
        flip_idx in 0usize..64,
    ) {
        let keys = distinct_keys(3, base_seed);
        let k1 = &keys[0];
        let k2 = &keys[1];
        let unknown = &keys[2];

        let mut lineage = KeyLineage::new();
        lineage.enroll(k1.verifying_key().to_bytes(), enroll_at).unwrap();
        let rot_at = enroll_at.saturating_add(rot_delta);
        lineage.rotate(k2.verifying_key().to_bytes(), rot_at, overlap).unwrap();

        let sig1 = k1.sign(&msg).to_bytes();
        let sig2 = k2.sign(&msg).to_bytes();
        let sig_unknown = unknown.sign(&msg).to_bytes();

        // Historical attribution before rotation.
        let attr_hist = lineage
            .verify_at(&k1.verifying_key().to_bytes(), &msg, &sig1, enroll_at)
            .unwrap();
        prop_assert_eq!(attr_hist.generation, 1);
        prop_assert_eq!(attr_hist.fingerprint, lineage.generation(1).unwrap().fingerprint());

        // Overlap window: both k1 and k2 verify at rot_at.
        let attr_ov1 = lineage
            .verify_at(&k1.verifying_key().to_bytes(), &msg, &sig1, rot_at)
            .unwrap();
        let attr_ov2 = lineage
            .verify_at(&k2.verifying_key().to_bytes(), &msg, &sig2, rot_at)
            .unwrap();
        prop_assert_eq!(attr_ov1.generation, 1);
        prop_assert_eq!(attr_ov2.generation, 2);

        // Post-overlap: k1 fails closed with KeyNotValidAtTime.
        let expired_at = rot_at.saturating_add(overlap);
        prop_assert_eq!(
            lineage.verify_at(&k1.verifying_key().to_bytes(), &msg, &sig1, expired_at),
            Err(LifecycleError::KeyNotValidAtTime {
                generation: 1,
                at: expired_at,
            })
        );

        // Unknown key fails closed.
        prop_assert_eq!(
            lineage.verify_at(&unknown.verifying_key().to_bytes(), &msg, &sig_unknown, rot_at),
            Err(LifecycleError::UnknownKey)
        );

        // Tampered signature fails closed with BadSignature.
        let mut bad_sig = sig2;
        bad_sig[flip_idx] ^= 0x01;
        prop_assert_eq!(
            lineage.verify_at(&k2.verifying_key().to_bytes(), &msg, &bad_sig, rot_at),
            Err(LifecycleError::BadSignature)
        );
    }

    #[test]
    fn error_paths_and_saturation_boundaries(
        base_seed in any::<u8>(),
        enroll_at in 1u64..10_000,
    ) {
        let keys = distinct_keys(2, base_seed);
        let vk1 = keys[0].verifying_key().to_bytes();
        let vk2 = keys[1].verifying_key().to_bytes();

        let mut lineage = KeyLineage::new();
        prop_assert_eq!(
            lineage.rotate(vk1, enroll_at, 10),
            Err(LifecycleError::NotEnrolled)
        );

        lineage.enroll(vk1, enroll_at).unwrap();
        prop_assert_eq!(
            lineage.enroll(vk2, enroll_at + 1),
            Err(LifecycleError::AlreadyEnrolled)
        );
        prop_assert_eq!(
            lineage.rotate(vk2, enroll_at, 10),
            Err(LifecycleError::NonMonotonicRotation {
                current_from: enroll_at,
                at: enroll_at,
            })
        );
        prop_assert_eq!(
            lineage.rotate(vk1, enroll_at + 1, 10),
            Err(LifecycleError::DuplicateKey)
        );

        // Saturating overlap at u64::MAX does not panic or wrap.
        let g2 = lineage.rotate(vk2, enroll_at + 1, LogicalTime::MAX).unwrap();
        prop_assert_eq!(g2, 2);
        prop_assert_eq!(lineage.generation(1).unwrap().valid_until, Some(LogicalTime::MAX));
    }
}

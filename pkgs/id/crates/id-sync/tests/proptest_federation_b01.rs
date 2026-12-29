//! Property-based tests for B01 key lifecycle (`b01_key_lifecycle.rs`).
//!
//! Verifies enrollment/rotation state transitions, monotonic time enforcement,
//! duplicate-key rejection, saturating overlap bounds near `u64::MAX`,
//! bijective lineage links, historical signature preservation across arbitrary
//! future rotations, and window-boundary / tamper rejection.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

#[path = "../src/federation/slices/b01_key_lifecycle.rs"]
mod b01_key_lifecycle;

use b01_key_lifecycle::{KeyLineage, LifecycleError};
use ed25519_dalek::{Signer, SigningKey};
use proptest::prelude::*;

fn keypair(seed: [u8; 32]) -> (SigningKey, [u8; 32]) {
    let sk = SigningKey::from_bytes(&seed);
    let vk = sk.verifying_key().to_bytes();
    (sk, vk)
}

proptest! {
    #[test]
    fn enrollment_and_uninitialized_rotation_invariants(
        seed1 in any::<[u8; 32]>(),
        seed2 in any::<[u8; 32]>(),
        t1 in any::<u64>(),
        t2 in any::<u64>(),
        overlap in any::<u64>(),
    ) {
        let (_, vk1) = keypair(seed1);
        let (_, vk2) = keypair(seed2);

        let mut lineage = KeyLineage::new();
        prop_assert!(lineage.current().is_none());
        prop_assert!(lineage.generations().is_empty());
        prop_assert_eq!(lineage.rotate(vk1, t1, overlap), Err(LifecycleError::NotEnrolled));

        prop_assert_eq!(lineage.enroll(vk1, t1), Ok(1));
        let cur = lineage.current().unwrap();
        prop_assert_eq!(cur.generation, 1);
        prop_assert_eq!(cur.verifying_key, vk1);
        prop_assert_eq!(cur.valid_from, t1);
        prop_assert_eq!(cur.valid_until, None);
        prop_assert_eq!(cur.supersedes, None);
        prop_assert_eq!(cur.superseded_by, None);
        prop_assert_eq!(cur.fingerprint().len(), 64);

        // Second enrollment always fails and leaves lineage untouched.
        prop_assert_eq!(lineage.enroll(vk2, t2), Err(LifecycleError::AlreadyEnrolled));
        prop_assert_eq!(lineage.generations().len(), 1);
    }

    #[test]
    fn rotation_enforces_monotonic_time_unique_keys_and_saturating_overlap(
        seed1 in any::<[u8; 32]>(),
        seed2 in any::<[u8; 32]>(),
        seed3 in any::<[u8; 32]>(),
        t0 in 1u64..(u64::MAX - 10_000),
        delta1 in 1u64..1_000,
        overlap1 in any::<u64>(),
        bad_backstep in 0u64..500,
    ) {
        let (_, vk1) = keypair(seed1);
        let (_, vk2) = keypair(seed2);
        let (_, vk3) = keypair(seed3);
        prop_assume!(vk1 != vk2 && vk2 != vk3 && vk1 != vk3);

        let mut lineage = KeyLineage::new();
        lineage.enroll(vk1, t0).unwrap();

        // Non-monotonic rotation (at <= valid_from) is rejected without mutation.
        let bad_at = t0.saturating_sub(bad_backstep);
        prop_assert_eq!(
            lineage.rotate(vk2, bad_at, overlap1),
            Err(LifecycleError::NonMonotonicRotation {
                current_from: t0,
                at: bad_at,
            })
        );
        prop_assert_eq!(lineage.generations().len(), 1);

        // Duplicate key at valid future timestamp is rejected without mutation.
        let t1 = t0 + delta1;
        prop_assert_eq!(lineage.rotate(vk1, t1, overlap1), Err(LifecycleError::DuplicateKey));
        prop_assert_eq!(lineage.generations().len(), 1);

        // Valid rotation links generation 1 <-> 2 and saturates valid_until cleanly.
        prop_assert_eq!(lineage.rotate(vk2, t1, overlap1), Ok(2));
        let gens = lineage.generations();
        prop_assert_eq!(gens.len(), 2);
        prop_assert_eq!(gens[0].generation, 1);
        prop_assert_eq!(gens[0].valid_until, Some(t1.saturating_add(overlap1)));
        prop_assert_eq!(gens[0].superseded_by, Some(2));
        prop_assert_eq!(gens[1].generation, 2);
        prop_assert_eq!(gens[1].valid_from, t1);
        prop_assert_eq!(gens[1].valid_until, None);
        prop_assert_eq!(gens[1].supersedes, Some(1));
        prop_assert_eq!(gens[1].superseded_by, None);

        // Reusing historical generation 1 key on a later rotation is also rejected.
        prop_assert_eq!(
            lineage.rotate(vk1, t1 + 1, 10),
            Err(LifecycleError::DuplicateKey)
        );
        prop_assert_eq!(lineage.rotate(vk3, t1 + 1, 10), Ok(3));
        prop_assert_eq!(lineage.generations().len(), 3);
    }

    #[test]
    fn historical_signatures_survive_rotations_and_boundaries_reject_outside_window(
        seeds in prop::collection::vec(any::<[u8; 32]>(), 2..=5),
        t0 in 10u64..10_000,
        steps in prop::collection::vec((1u64..500, 0u64..200), 1..=4),
        msg in prop::collection::vec(any::<u8>(), 1..=64),
        unknown_seed in any::<[u8; 32]>(),
    ) {
        let mut pairs: Vec<(SigningKey, [u8; 32])> = Vec::new();
        for s in seeds {
            let pair = keypair(s);
            if !pairs.iter().any(|(_, vk)| *vk == pair.1) {
                pairs.push(pair);
            }
        }
        prop_assume!(pairs.len() >= 2);
        let (unknown_sk, unknown_vk) = keypair(unknown_seed);
        prop_assume!(!pairs.iter().any(|(_, vk)| *vk == unknown_vk));

        let mut lineage = KeyLineage::new();
        lineage.enroll(pairs[0].1, t0).unwrap();

        let mut cursor = t0;
        let rot_count = (pairs.len() - 1).min(steps.len());
        let mut signed_history: Vec<(u64, [u8; 32], [u8; 64], u64)> = Vec::new();

        // Record a valid historical signature at enrollment time for generation 1.
        let sig0 = pairs[0].0.sign(&msg).to_bytes();
        signed_history.push((1, pairs[0].1, sig0, t0));

        for i in 0..rot_count {
            let (delta, overlap) = steps[i];
            cursor += delta;
            let gen_n = lineage.rotate(pairs[i + 1].1, cursor, overlap).unwrap();
            let sig = pairs[i + 1].0.sign(&msg).to_bytes();
            signed_history.push((gen_n, pairs[i + 1].1, sig, cursor));
        }

        // Every historical event still verifies with its original generation and fingerprint.
        for (expected_gen, vk, sig, signed_at) in &signed_history {
            let attr = lineage.verify_at(vk, &msg, sig, *signed_at).unwrap();
            prop_assert_eq!(attr.generation, *expected_gen);
            let record = &lineage.generations()[usize::try_from(*expected_gen - 1).unwrap()];
            prop_assert_eq!(attr.fingerprint, record.fingerprint());
        }

        // Unknown key is always rejected with UnknownKey.
        let unknown_sig = unknown_sk.sign(&msg).to_bytes();
        prop_assert_eq!(
            lineage.verify_at(&unknown_vk, &msg, &unknown_sig, cursor),
            Err(LifecycleError::UnknownKey)
        );

        // Before valid_from and at/after valid_until fail with KeyNotValidAtTime.
        let g1 = &lineage.generations()[0];
        prop_assert!(!g1.covers(g1.valid_from - 1));
        prop_assert_eq!(
            lineage.verify_at(&g1.verifying_key, &msg, &sig0, g1.valid_from - 1),
            Err(LifecycleError::KeyNotValidAtTime {
                generation: 1,
                at: g1.valid_from - 1,
            })
        );
        if let Some(until) = g1.valid_until {
            prop_assert!(!g1.covers(until));
            prop_assert_eq!(
                lineage.verify_at(&g1.verifying_key, &msg, &sig0, until),
                Err(LifecycleError::KeyNotValidAtTime {
                    generation: 1,
                    at: until,
                })
            );
        }

        // Tampered message within a valid window fails with BadSignature.
        let mut tampered = msg;
        tampered[0] ^= 0xff;
        prop_assert_eq!(
            lineage.verify_at(&pairs[0].1, &tampered, &sig0, t0),
            Err(LifecycleError::BadSignature)
        );
    }
}

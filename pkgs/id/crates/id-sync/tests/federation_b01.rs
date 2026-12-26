//! B01 key lifecycle — integration test (slice B01, #10183).
//!
//! Oracle (invariant, from the issue): a rotation preserves
//! verification/attribution of an event signed under the prior valid
//! key; key lineage is explicit.
//!
//! Independence: signatures here are produced by ed25519-dalek
//! directly and by a hard-coded RFC 8032 golden vector — never by
//! the module under test, which only verifies and manages lineage.
//! The federation roots deliberately do not declare slice modules
//! (slice 9110-02), so this test includes the slice file by path;
//! #9110-09 wires versioned public exports later.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "../src/federation/slices/b01_key_lifecycle.rs"]
mod b01_key_lifecycle;

use b01_key_lifecycle::{KeyLineage, LifecycleError};
use ed25519_dalek::{Signer, SigningKey};

fn hex_bytes(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).expect("test vector hex"))
        .collect()
}

fn keypair(seed: [u8; 32]) -> (SigningKey, [u8; 32]) {
    let sk = SigningKey::from_bytes(&seed);
    let vk = sk.verifying_key().to_bytes();
    (sk, vk)
}

fn sign(sk: &SigningKey, msg: &[u8]) -> [u8; 64] {
    sk.sign(msg).to_bytes()
}

/// RFC 8032 section 7.1, TEST 3: an independent golden vector
/// (verify-only: public key, message, signature).
const RFC_PUBLIC: &str = "fc51cd8e6218a1a38da47ed00230f0580816ed13ba3303ac5deb911548908025";
const RFC_MESSAGE: &str = "af82";
const RFC_SIGNATURE: &str = "6291d657deec24024827e69c3abe01a30ce548a284743a445e3680d7db5ac3ac18ff9b538d16f290ae67f760984dc6594a7c15e9716ed28dc027beceea1ec40a";

#[test]
fn rotation_preserves_prior_key_events_with_attribution() {
    let (sk_a, key_a) = keypair([3u8; 32]);
    let (_sk_b, key_b) = keypair([9u8; 32]);
    let mut lineage = KeyLineage::new();
    assert_eq!(lineage.enroll(key_a, 100).unwrap(), 1);

    // Event signed while generation 1 is the only, current key.
    let event = b"federation event signed under generation 1";
    let sig = sign(&sk_a, event);

    // Rotate at t=200 with a 50-second overlap for generation 1.
    assert_eq!(lineage.rotate(key_b, 200, 50).unwrap(), 2);

    // The invariant: the pre-rotation event still verifies, and it
    // attributes to generation 1 — not to the current generation.
    let att = lineage.verify_at(&key_a, event, &sig, 110).unwrap();
    assert_eq!(att.generation, 1);
    assert_eq!(att.fingerprint, lineage.generations()[0].fingerprint());
}

#[test]
fn overlap_window_bounds_old_key_signing_not_history() {
    let (sk_a, key_a) = keypair([3u8; 32]);
    let (sk_b, key_b) = keypair([9u8; 32]);
    let mut lineage = KeyLineage::new();
    lineage.enroll(key_a, 100).unwrap();
    lineage.rotate(key_b, 200, 50).unwrap();

    // Inside the overlap (t=240 < 250): the old key still signs.
    let in_overlap = sign(&sk_a, b"signed during overlap");
    assert_eq!(
        lineage
            .verify_at(&key_a, b"signed during overlap", &in_overlap, 240)
            .unwrap()
            .generation,
        1
    );
    // After the overlap closes (t=260): the old key may not sign new
    // events, even though its signature is cryptographically valid.
    let after = sign(&sk_a, b"signed after overlap");
    assert_eq!(
        lineage.verify_at(&key_a, b"signed after overlap", &after, 260),
        Err(LifecycleError::KeyNotValidAtTime {
            generation: 1,
            at: 260
        })
    );
    // The new key signs from the rotation instant, not before.
    let by_b = sign(&sk_b, b"signed by generation 2");
    assert_eq!(
        lineage
            .verify_at(&key_b, b"signed by generation 2", &by_b, 210)
            .unwrap()
            .generation,
        2
    );
    assert_eq!(
        lineage.verify_at(&key_b, b"signed by generation 2", &by_b, 150),
        Err(LifecycleError::KeyNotValidAtTime {
            generation: 2,
            at: 150
        })
    );
}

#[test]
fn rfc8032_golden_vector_verifies_through_lineage_after_rotation() {
    let public: [u8; 32] = hex_bytes(RFC_PUBLIC).try_into().unwrap();
    let message = hex_bytes(RFC_MESSAGE);
    let signature: [u8; 64] = hex_bytes(RFC_SIGNATURE).try_into().unwrap();

    let (_sk_b, key_b) = keypair([9u8; 32]);
    let mut lineage = KeyLineage::new();
    lineage.enroll(public, 100).unwrap();
    lineage.rotate(key_b, 200, 50).unwrap();
    // The golden-vector event, signed at t=120 under generation 1,
    // verifies after rotation and attributes to generation 1.
    let att = lineage
        .verify_at(&public, &message, &signature, 120)
        .unwrap();
    assert_eq!(att.generation, 1);
}

#[test]
fn unknown_key_and_bad_signature_are_distinct_failures() {
    let (sk_a, key_a) = keypair([3u8; 32]);
    let (sk_c, key_c) = keypair([42u8; 32]);
    let mut lineage = KeyLineage::new();
    lineage.enroll(key_a, 100).unwrap();

    let by_stranger = sign(&sk_c, b"hello");
    assert_eq!(
        lineage.verify_at(&key_c, b"hello", &by_stranger, 110),
        Err(LifecycleError::UnknownKey)
    );
    let genuine = sign(&sk_a, b"hello");
    assert_eq!(
        lineage.verify_at(&key_a, b"tampered", &genuine, 110),
        Err(LifecycleError::BadSignature)
    );
}

#[test]
fn lineage_chain_is_explicit_and_rotations_are_monotone() {
    let (_a, key_a) = keypair([3u8; 32]);
    let (_b, key_b) = keypair([9u8; 32]);
    let (_c, key_c) = keypair([42u8; 32]);
    let mut lineage = KeyLineage::new();
    lineage.enroll(key_a, 100).unwrap();
    lineage.rotate(key_b, 200, 50).unwrap();
    lineage.rotate(key_c, 300, 0).unwrap();

    let gens = lineage.generations();
    assert_eq!(gens.len(), 3);
    assert_eq!(gens[0].supersedes, None);
    assert_eq!(gens[0].superseded_by, Some(2));
    assert_eq!(gens[0].valid_until, Some(250));
    assert_eq!(gens[1].supersedes, Some(1));
    assert_eq!(gens[1].superseded_by, Some(3));
    assert_eq!(gens[1].valid_until, Some(300));
    assert_eq!(gens[2].supersedes, Some(2));
    assert_eq!(gens[2].superseded_by, None);
    assert_eq!(gens[2].valid_until, None);
    assert_eq!(lineage.current().unwrap().generation, 3);

    // Rotations must move forward in time and never reuse a key.
    assert!(matches!(
        lineage.rotate(key_a, 400, 0),
        Err(LifecycleError::DuplicateKey)
    ));
    let (_d, key_d) = keypair([77u8; 32]);
    assert!(matches!(
        lineage.rotate(key_d, 300, 0),
        Err(LifecycleError::NonMonotonicRotation { .. })
    ));
    assert!(matches!(
        lineage.enroll(key_d, 500),
        Err(LifecycleError::AlreadyEnrolled)
    ));
}

mod b01_proptests {
    use super::*;
    use proptest::prelude::*;

    fn distinct_keypairs(seeds: &[[u8; 32]]) -> Vec<(SigningKey, [u8; 32])> {
        let mut out: Vec<(SigningKey, [u8; 32])> = Vec::new();
        for &seed in seeds {
            let pair = keypair(seed);
            if !out.iter().any(|(_, vk)| vk == &pair.1) {
                out.push(pair);
            }
        }
        out
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]

        /// Multi-rotation lineage maintains explicit doubly-linked generations,
        /// strictly increasing generation numbers 1..=N, and preserves historical
        /// verification and exact generation attribution after arbitrary rotations.
        #[test]
        fn prop_multi_rotation_preserves_history_and_chain_links(
            seeds in prop::collection::vec(any::<[u8; 32]>(), 2..=6),
            start_t in 1u64..100_000,
            deltas in prop::collection::vec(1u64..10_000, 1..=5),
            overlaps in prop::collection::vec(0u64..5_000, 1..=5),
            msg in prop::collection::vec(any::<u8>(), 0..64),
        ) {
            let pairs = distinct_keypairs(&seeds);
            prop_assume!(pairs.len() >= 2);

            let mut lineage = KeyLineage::new();
            let g1 = lineage.enroll(pairs[0].1, start_t).unwrap();
            prop_assert_eq!(g1, 1);

            let mut rot_times = vec![start_t];
            let mut cur_t = start_t;
            let rot_count = (pairs.len() - 1).min(deltas.len()).min(overlaps.len());
            for idx in 0..rot_count {
                cur_t = cur_t.saturating_add(deltas[idx]);
                let expected_gen = (idx as u64) + 2;
                let got_gen = lineage
                    .rotate(pairs[idx + 1].1, cur_t, overlaps[idx])
                    .unwrap();
                prop_assert_eq!(got_gen, expected_gen);
                rot_times.push(cur_t);
            }

            let gens = lineage.generations();
            prop_assert_eq!(gens.len(), rot_count + 1);
            prop_assert_eq!(lineage.current(), gens.last());

            // Verify explicit doubly-linked chain invariants.
            for (i, g) in gens.iter().enumerate() {
                let expected_gen = (i as u64) + 1;
                prop_assert_eq!(g.generation, expected_gen);
                prop_assert_eq!(g.valid_from, rot_times[i]);
                if i == 0 {
                    prop_assert_eq!(g.supersedes, None);
                } else {
                    prop_assert_eq!(g.supersedes, Some(expected_gen - 1));
                }
                if i + 1 == gens.len() {
                    prop_assert_eq!(g.superseded_by, None);
                    prop_assert_eq!(g.valid_until, None);
                } else {
                    prop_assert_eq!(g.superseded_by, Some(expected_gen + 1));
                    let expected_until = rot_times[i + 1].saturating_add(overlaps[i]);
                    prop_assert_eq!(g.valid_until, Some(expected_until));
                }

                // Event signed at g.valid_from verifies and attributes to g.generation
                // even after all subsequent rotations have completed.
                let sig = sign(&pairs[i].0, &msg);
                let att = lineage.verify_at(&pairs[i].1, &msg, &sig, g.valid_from).unwrap();
                prop_assert_eq!(att.generation, expected_gen);
                prop_assert_eq!(att.fingerprint, g.fingerprint());
            }
        }

        /// Overlap window half-open interval [valid_from, valid_until) holds at
        /// every boundary including overlap == 0 and saturating u64::MAX.
        #[test]
        fn prop_overlap_window_half_open_boundaries(
            seed_a in any::<[u8; 32]>(),
            seed_b in any::<[u8; 32]>(),
            t_enroll in 1u64..1_000_000,
            delta in 1u64..1_000_000,
            overlap in 0u64..1_000_000,
            msg in prop::collection::vec(any::<u8>(), 1..32),
        ) {
            let (sk_a, vk_a) = keypair(seed_a);
            let (sk_b, vk_b) = keypair(seed_b);
            prop_assume!(vk_a != vk_b);

            let t_rot = t_enroll.saturating_add(delta);
            let until = t_rot.saturating_add(overlap);

            let mut lineage = KeyLineage::new();
            lineage.enroll(vk_a, t_enroll).unwrap();
            lineage.rotate(vk_b, t_rot, overlap).unwrap();

            let sig_a = sign(&sk_a, &msg);
            let sig_b = sign(&sk_b, &msg);

            // Before valid_from -> rejected for both generations.
            prop_assert_eq!(
                lineage.verify_at(&vk_a, &msg, &sig_a, t_enroll - 1),
                Err(LifecycleError::KeyNotValidAtTime {
                    generation: 1,
                    at: t_enroll - 1,
                })
            );
            prop_assert_eq!(
                lineage.verify_at(&vk_b, &msg, &sig_b, t_rot - 1),
                Err(LifecycleError::KeyNotValidAtTime {
                    generation: 2,
                    at: t_rot - 1,
                })
            );

            // Last valid instant for generation 1 is until - 1 (since t_enroll < t_rot <= until).
            let last_ok = until - 1;
            let att_last = lineage.verify_at(&vk_a, &msg, &sig_a, last_ok).unwrap();
            prop_assert_eq!(att_last.generation, 1);

            // Exclusive upper bound `until` is rejected for generation 1.
            prop_assert_eq!(
                lineage.verify_at(&vk_a, &msg, &sig_a, until),
                Err(LifecycleError::KeyNotValidAtTime {
                    generation: 1,
                    at: until,
                })
            );

            // Generation 2 has open upper bound: verifies at t_rot and at u64::MAX.
            prop_assert_eq!(
                lineage.verify_at(&vk_b, &msg, &sig_b, t_rot).unwrap().generation,
                2
            );
            prop_assert_eq!(
                lineage.verify_at(&vk_b, &msg, &sig_b, u64::MAX).unwrap().generation,
                2
            );
        }

        /// Error paths: NotEnrolled, AlreadyEnrolled, NonMonotonicRotation,
        /// DuplicateKey, UnknownKey, and BadSignature on single-bit tamper.
        #[test]
        fn prop_error_paths_and_tamper_rejection(
            seed_a in any::<[u8; 32]>(),
            seed_b in any::<[u8; 32]>(),
            t_enroll in 10u64..10_000,
            bad_rot_offset in 0u64..=10,
            msg in prop::collection::vec(any::<u8>(), 1..64),
            flip_byte_idx in 0usize..64,
            flip_bit in 0u8..8,
        ) {
            let (sk_a, vk_a) = keypair(seed_a);
            let (_sk_b, vk_b) = keypair(seed_b);
            prop_assume!(vk_a != vk_b);

            let mut lineage = KeyLineage::new();
            // Rotate before enroll fails with NotEnrolled.
            prop_assert_eq!(
                lineage.rotate(vk_a, t_enroll, 0),
                Err(LifecycleError::NotEnrolled)
            );

            lineage.enroll(vk_a, t_enroll).unwrap();
            // Second enroll fails with AlreadyEnrolled.
            prop_assert_eq!(
                lineage.enroll(vk_b, t_enroll + 1),
                Err(LifecycleError::AlreadyEnrolled)
            );

            // Non-monotonic rotation (at <= current_from) fails.
            let bad_at = t_enroll - bad_rot_offset;
            prop_assert_eq!(
                lineage.rotate(vk_b, bad_at, 0),
                Err(LifecycleError::NonMonotonicRotation {
                    current_from: t_enroll,
                    at: bad_at,
                })
            );

            // Reusing an existing key fails with DuplicateKey.
            prop_assert_eq!(
                lineage.rotate(vk_a, t_enroll + 1, 0),
                Err(LifecycleError::DuplicateKey)
            );

            // Unknown key fails with UnknownKey.
            let sig_a = sign(&sk_a, &msg);
            prop_assert_eq!(
                lineage.verify_at(&vk_b, &msg, &sig_a, t_enroll),
                Err(LifecycleError::UnknownKey)
            );

            // Single-bit flip in signature fails with BadSignature.
            let mut tampered_sig = sig_a;
            tampered_sig[flip_byte_idx] ^= 1u8 << flip_bit;
            prop_assert_eq!(
                lineage.verify_at(&vk_a, &msg, &tampered_sig, t_enroll),
                Err(LifecycleError::BadSignature)
            );
        }

        /// Fingerprint is deterministic, 64 lowercase hex chars, and injective.
        #[test]
        fn prop_fingerprint_format_and_injectivity(
            seed_a in any::<[u8; 32]>(),
            seed_b in any::<[u8; 32]>(),
        ) {
            let (_sk_a, vk_a) = keypair(seed_a);
            let (_sk_b, vk_b) = keypair(seed_b);
            let mut la = KeyLineage::new();
            let mut lb = KeyLineage::new();
            la.enroll(vk_a, 1).unwrap();
            lb.enroll(vk_b, 1).unwrap();

            let fp_a = la.generations()[0].fingerprint();
            let fp_b = lb.generations()[0].fingerprint();
            prop_assert_eq!(fp_a.len(), 64);
            prop_assert!(fp_a.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
            prop_assert_eq!(fp_a == fp_b, vk_a == vk_b);
        }
    }
}

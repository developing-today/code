//! Property-based tests for [`id_sync::federation::slices::b01_key_lifecycle`].
//!
//! Covers [`KeyLineage`] enrollment, monotonic rotation, overlap windows,
//! duplicate-key rejection, historical verification attribution across
//! arbitrary rotations, expiry boundary checks, and signature tamper refusal.

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b01_key_lifecycle::{
    Attribution, KeyLineage, LifecycleError,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn rotation_chain_preserves_lineage_links_and_historical_verification(
        seeds in prop::collection::btree_set(any::<[u8; 32]>(), 2..=5),
        base_time in 1u64..=10_000u64,
        deltas in prop::collection::vec(1u64..=1_000u64, 4),
        overlaps in prop::collection::vec(0u64..=500u64, 4),
        message in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        let keys: Vec<SigningKey> = seeds
            .into_iter()
            .map(|seed| SigningKey::from_bytes(&seed))
            .collect();

        let mut lineage = KeyLineage::new();
        prop_assert!(lineage.is_empty());
        prop_assert_eq!(lineage.len(), 0);
        prop_assert!(lineage.current().is_none());

        let mut recorded = Vec::with_capacity(keys.len());
        let mut cursor = base_time;

        let Some((first_key, rest_keys)) = keys.split_first() else {
            return Err(TestCaseError::fail("strategy guarantees at least 2 keys"));
        };
        let first_vk = first_key.verifying_key().to_bytes();
        prop_assert_eq!(lineage.enroll(first_vk, cursor), Ok(1));
        prop_assert_eq!(
            lineage.enroll(first_vk, cursor),
            Err(LifecycleError::AlreadyEnrolled)
        );
        recorded.push((1u64, first_vk, first_key.sign(&message).to_bytes(), cursor));

        for ((idx, key), (delta, overlap)) in rest_keys
            .iter()
            .enumerate()
            .zip(deltas.into_iter().zip(overlaps))
        {
            let vk = key.verifying_key().to_bytes();
            // Non-monotonic rotation at current valid_from must fail.
            prop_assert_eq!(
                lineage.rotate(vk, cursor, overlap),
                Err(LifecycleError::NonMonotonicRotation {
                    current_from: cursor,
                    at: cursor,
                })
            );
            // Duplicate key rotation after advancing time must fail.
            let next_at = cursor.saturating_add(delta);
            prop_assert_eq!(
                lineage.rotate(first_vk, next_at, overlap),
                Err(LifecycleError::DuplicateKey)
            );

            let expected_gen = u64::try_from(idx).unwrap_or(0).saturating_add(2);
            prop_assert_eq!(lineage.rotate(vk, next_at, overlap), Ok(expected_gen));
            cursor = next_at;
            recorded.push((expected_gen, vk, key.sign(&message).to_bytes(), cursor));
        }

        prop_assert_eq!(lineage.len(), keys.len());
        prop_assert!(!lineage.is_empty());

        // Verify lineage chain invariants and historical verification for every generation.
        for (expected_gen, vk, sig, signed_at) in &recorded {
            let Some(gen_rec) = lineage.generation(*expected_gen) else {
                return Err(TestCaseError::fail("enrolled generation must be addressable"));
            };
            prop_assert_eq!(gen_rec.generation, *expected_gen);
            prop_assert_eq!(gen_rec.verifying_key, *vk);
            prop_assert_eq!(gen_rec.valid_from, *signed_at);
            prop_assert_eq!(gen_rec.fingerprint().len(), 64);

            let expected_attr = Attribution {
                generation: *expected_gen,
                fingerprint: gen_rec.fingerprint(),
            };
            prop_assert_eq!(
                lineage.verify_at(vk, &message, sig, *signed_at),
                Ok(expected_attr)
            );

            // Before valid_from is never valid.
            prop_assert_eq!(
                lineage.verify_at(vk, &message, sig, signed_at - 1),
                Err(LifecycleError::KeyNotValidAtTime {
                    generation: *expected_gen,
                    at: signed_at - 1,
                })
            );

            if let Some(until) = gen_rec.valid_until {
                prop_assert!(!gen_rec.is_current());
                prop_assert!(gen_rec.is_expired_at(until));
                prop_assert_eq!(gen_rec.remaining_validity_at(until), Some(0));
                prop_assert_eq!(
                    lineage.verify_at(vk, &message, sig, until),
                    Err(LifecycleError::KeyNotValidAtTime {
                        generation: *expected_gen,
                        at: until,
                    })
                );
            } else {
                prop_assert!(gen_rec.is_current());
                prop_assert!(!gen_rec.is_expired_at(*signed_at));
                prop_assert_eq!(gen_rec.remaining_validity_at(*signed_at), None);
            }
        }
    }

    #[test]
    fn unenrolled_unknown_key_and_flipped_signature_are_rejected(
        seed_enrolled in any::<[u8; 32]>(),
        seed_unknown in any::<[u8; 32]>(),
        at in 0u64..=1_000_000u64,
        message in prop::collection::vec(any::<u8>(), 0..=64),
        flip_index in 0usize..64usize,
    ) {
        prop_assume!(seed_enrolled != seed_unknown);

        let key_enrolled = SigningKey::from_bytes(&seed_enrolled);
        let key_unknown = SigningKey::from_bytes(&seed_unknown);
        let vk_enrolled = key_enrolled.verifying_key().to_bytes();
        let vk_unknown = key_unknown.verifying_key().to_bytes();
        let sig_enrolled = key_enrolled.sign(&message).to_bytes();

        let mut lineage = KeyLineage::new();
        prop_assert_eq!(
            lineage.rotate(vk_enrolled, at, 10),
            Err(LifecycleError::NotEnrolled)
        );
        prop_assert_eq!(
            lineage.verify_at(&vk_enrolled, &message, &sig_enrolled, at),
            Err(LifecycleError::UnknownKey)
        );

        prop_assert_eq!(lineage.enroll(vk_enrolled, at), Ok(1));
        prop_assert_eq!(
            lineage.verify_at(&vk_unknown, &message, &sig_enrolled, at),
            Err(LifecycleError::UnknownKey)
        );

        let mut bad_sig = sig_enrolled;
        if let Some(byte) = bad_sig.get_mut(flip_index) {
            *byte ^= 0x01;
        }
        prop_assert_eq!(
            lineage.verify_at(&vk_enrolled, &message, &bad_sig, at),
            Err(LifecycleError::BadSignature)
        );
    }
}

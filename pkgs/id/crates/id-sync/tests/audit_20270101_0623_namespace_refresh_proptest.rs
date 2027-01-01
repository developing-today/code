//! Property-based audit suite for `id_sync::namespace_refresh` (#4406, #25105).
//!
//! Covers:
//! - Jittered `refresh_at` determinism, ±20% around 75% bounds, tiny-TTL and `u64::MAX` saturation
//! - `Singleflight` stateful reference-model equivalence across arbitrary join/land sequences
//! - `offline_answer` staleness classification across clock skew, zero-TTL, within-lease, and stale boundaries
//! - `NamespaceSnapshot::sign` / `SnapshotHolder::admit` round-trips and strict monotonic generations
//! - Tampered digest, forged signature, wrong registry, and signed-but-malformed CBOR refusal without state mutation

use std::collections::BTreeMap;

use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::namespace_refresh::{
    Flight, JITTER_PER_MILLE, NamespaceSnapshot, OfflineAnswer, REFRESH_CENTRE_PER_MILLE,
    SNAPSHOT_VERSION, SignedSnapshot, Singleflight, SnapshotError, SnapshotHolder, Staleness,
    Verified, offline_answer, refresh_at,
};
use proptest::prelude::*;

#[derive(Debug, Clone)]
enum SfOp {
    Join(u8),
    Land(u8),
}

fn sf_op_strategy() -> impl Strategy<Value = SfOp> {
    prop_oneof![
        (0u8..6).prop_map(SfOp::Join),
        (0u8..6).prop_map(SfOp::Land),
    ]
}

fn bindings_strategy() -> impl Strategy<Value = BTreeMap<String, Vec<u8>>> {
    prop::collection::btree_map(
        "[a-z0-9]{1,8}",
        prop::collection::vec(any::<u8>(), 0..16),
        0..6,
    )
}

proptest! {
    #[test]
    fn refresh_at_respects_bounds_determinism_and_saturation(
        granted_at in any::<u64>(),
        ttl_ms in 0u64..=u64::MAX / 4,
        requester in any::<[u8; 32]>(),
        name in prop::collection::vec(any::<u8>(), 0..32),
    ) {
        let at = refresh_at(granted_at, ttl_ms, &requester, &name);
        prop_assert_eq!(at, refresh_at(granted_at, ttl_ms, &requester, &name));
        prop_assert!(at >= granted_at);

        if ttl_ms <= 1 {
            prop_assert_eq!(at, granted_at);
        } else if let Some(expiry) = granted_at.checked_add(ttl_ms) {
            prop_assert!(at < expiry);
            let delay = u128::from(at.saturating_sub(granted_at));
            let centre = u128::from(ttl_ms) * u128::from(REFRESH_CENTRE_PER_MILLE) / 1000;
            let spread = centre * u128::from(JITTER_PER_MILLE) / 1000;
            let lower = centre.saturating_sub(spread);
            let upper = (centre + spread).min(u128::from(ttl_ms.saturating_sub(1)));
            prop_assert!(delay >= lower.min(upper));
            prop_assert!(delay <= upper);
        } else {
            prop_assert!(at <= u64::MAX);
        }

        prop_assert_eq!(refresh_at(u64::MAX, ttl_ms, &requester, &name), u64::MAX);
    }

    #[test]
    fn singleflight_matches_reference_model(ops in prop::collection::vec(sf_op_strategy(), 1..80)) {
        let mut sf: Singleflight<u8> = Singleflight::new();
        let mut model: BTreeMap<u8, Vec<u64>> = BTreeMap::new();
        let mut next_waiter: u64 = 0;

        for op in ops {
            match op {
                SfOp::Join(key) => {
                    let actual = sf.join(&key);
                    let expected = if let Some(waiters) = model.get_mut(&key) {
                        let id = next_waiter;
                        next_waiter += 1;
                        waiters.push(id);
                        Flight::Wait(id)
                    } else {
                        model.insert(key, Vec::new());
                        Flight::Lead
                    };
                    prop_assert_eq!(actual, expected);
                }
                SfOp::Land(key) => {
                    let actual = sf.land(&key);
                    let expected = model.remove(&key).unwrap_or_default();
                    prop_assert_eq!(actual, expected);
                }
            }
            prop_assert_eq!(sf.len(), model.len());
            prop_assert_eq!(sf.is_empty(), model.is_empty());
            for k in 0u8..6 {
                prop_assert_eq!(sf.in_flight(&k), model.contains_key(&k));
            }
        }
    }

    #[test]
    fn offline_answer_badges_clock_skew_within_lease_and_stale_boundaries(
        value in any::<u32>(),
        verified_at in any::<u64>(),
        ttl_ms in any::<u64>(),
        now in any::<u64>(),
    ) {
        prop_assert_eq!(offline_answer::<u32>(None, now), None);

        let verified = Verified {
            value,
            verified_at,
            ttl_ms,
        };
        let expected_age = now.saturating_sub(verified_at);
        let expected_staleness = if expected_age < ttl_ms {
            Staleness::WithinLease {
                age_ms: expected_age,
            }
        } else {
            Staleness::Stale {
                age_ms: expected_age,
            }
        };
        prop_assert_eq!(
            offline_answer(Some(&verified), now),
            Some(OfflineAnswer {
                value,
                staleness: expected_staleness,
            })
        );
    }

    #[test]
    fn signed_snapshot_roundtrip_and_monotonic_generation_admission(
        registry in "[a-z0-9_-]{1,12}",
        key_seed in any::<[u8; 32]>(),
        generations in prop::collection::vec((0u64..1_000, bindings_strategy()), 1..10),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let mut holder = SnapshotHolder::new(registry.clone(), key.verifying_key());
        let mut max_gen: Option<u64> = None;

        for (generation, bindings) in generations {
            let snap = NamespaceSnapshot {
                registry: registry.clone(),
                generation,
                bindings,
            };
            let signed = match snap.sign(&key) {
                Ok(s) => s,
                Err(e) => {
                    return Err(TestCaseError::fail(format!("unexpected sign error: {e}")));
                }
            };
            prop_assert_eq!(signed.digest, *blake3::hash(&signed.blob).as_bytes());

            let prev_held = holder.held().cloned();
            let result = holder.admit(&signed.digest, &signed);
            let should_admit = max_gen.is_none_or(|g| generation > g);
            if should_admit {
                prop_assert_eq!(result, Ok(&snap));
                prop_assert_eq!(holder.held(), Some(&snap));
                max_gen = Some(generation);
            } else {
                prop_assert_eq!(result, Err(SnapshotError::NotNewer));
                prop_assert_eq!(holder.held(), prev_held.as_ref());
            }
        }
    }

    #[test]
    fn snapshot_holder_refuses_tampering_forgery_and_wrong_registry(
        registry in "[a-z0-9]{1,10}",
        other_suffix in "[a-z0-9]{1,6}",
        key_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        generation in 0u64..10_000,
        bindings in bindings_strategy(),
        flip_byte in any::<usize>(),
    ) {
        prop_assume!(key_seed != other_seed);
        let key = SigningKey::from_bytes(&key_seed);
        let other_key = SigningKey::from_bytes(&other_seed);
        let mut holder = SnapshotHolder::new(registry.clone(), key.verifying_key());

        let snap = NamespaceSnapshot {
            registry: registry.clone(),
            generation,
            bindings: bindings.clone(),
        };
        let signed = match snap.sign(&key) {
            Ok(s) => s,
            Err(e) => {
                return Err(TestCaseError::fail(format!("unexpected sign error: {e}")));
            }
        };

        // Wrong expected digest.
        let mut bad_expected = signed.digest;
        bad_expected[flip_byte % 32] ^= 0x01;
        prop_assert_eq!(
            holder.admit(&bad_expected, &signed),
            Err(SnapshotError::DigestMismatch)
        );

        // Tampered blob.
        let mut tampered_blob = signed.clone();
        let idx = flip_byte % tampered_blob.blob.len();
        tampered_blob.blob[idx] ^= 0x01;
        prop_assert_eq!(
            holder.admit(&signed.digest, &tampered_blob),
            Err(SnapshotError::DigestMismatch)
        );

        // Corrupted signature.
        let mut bad_sig = signed.clone();
        bad_sig.signature[flip_byte % 64] ^= 0x01;
        prop_assert_eq!(
            holder.admit(&signed.digest, &bad_sig),
            Err(SnapshotError::BadSignature)
        );

        // Signed by an untrusted key.
        let forged = match snap.sign(&other_key) {
            Ok(s) => s,
            Err(e) => {
                return Err(TestCaseError::fail(format!("unexpected sign error: {e}")));
            }
        };
        prop_assert_eq!(
            holder.admit(&forged.digest, &forged),
            Err(SnapshotError::BadSignature)
        );

        // Signed by the trusted key but for a different registry.
        let foreign_snap = NamespaceSnapshot {
            registry: format!("{registry}-{other_suffix}"),
            generation,
            bindings,
        };
        let foreign = match foreign_snap.sign(&key) {
            Ok(s) => s,
            Err(e) => {
                return Err(TestCaseError::fail(format!("unexpected sign error: {e}")));
            }
        };
        prop_assert_eq!(
            holder.admit(&foreign.digest, &foreign),
            Err(SnapshotError::WrongRegistry)
        );

        // None of the refused snapshots mutated holder state.
        prop_assert_eq!(holder.held(), None);
        for err in [
            SnapshotError::TooLarge,
            SnapshotError::DigestMismatch,
            SnapshotError::BadSignature,
            SnapshotError::Malformed,
            SnapshotError::WrongRegistry,
            SnapshotError::NotNewer,
        ] {
            prop_assert!(!err.to_string().is_empty());
        }
    }

    #[test]
    fn snapshot_holder_rejects_signed_malformed_cbor(
        registry in "[a-z0-9]{1,10}",
        key_seed in any::<[u8; 32]>(),
        bad_payload in prop::collection::vec(any::<u8>(), 0..32),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let mut holder = SnapshotHolder::new(registry, key.verifying_key());

        // Construct a syntactically invalid CBOR blob (prefix 0xff = CBOR break stop code)
        // that carries a valid BLAKE3 digest and valid Ed25519 signature from the trusted key.
        let mut blob = Vec::with_capacity(bad_payload.len() + 2);
        blob.push(0xff);
        prop_assert_eq!(SNAPSHOT_VERSION, 1);
        blob.push(0x01);
        blob.extend_from_slice(&bad_payload);

        let digest = *blake3::hash(&blob).as_bytes();
        let mut msg = b"id-sync/namespace-snapshot/v1\0".to_vec();
        msg.extend_from_slice(&digest);
        let signature = key.sign(&msg).to_bytes();

        let signed = SignedSnapshot {
            blob,
            digest,
            signature,
        };
        prop_assert_eq!(
            holder.admit(&digest, &signed),
            Err(SnapshotError::Malformed)
        );
        prop_assert_eq!(holder.held(), None);
    }
}

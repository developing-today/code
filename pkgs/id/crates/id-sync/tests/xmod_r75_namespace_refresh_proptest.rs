#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `id_sync::namespace_refresh` (Run 75 audit, Refs #4406).

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::{Signer as _, SigningKey};
use id_core::canonical_cbor::{Value, encode_canonical};
use id_sync::namespace_refresh::{
    Flight, JITTER_PER_MILLE, MAX_SNAPSHOT_BYTES, NamespaceSnapshot, REFRESH_CENTRE_PER_MILLE,
    SNAPSHOT_VERSION, SignedSnapshot, Singleflight, SnapshotError, SnapshotHolder, Staleness,
    Verified, offline_answer, refresh_at,
};
use proptest::prelude::*;

const SNAPSHOT_SIGNING_CONTEXT: &[u8] = b"id-sync/namespace-snapshot/v1\0";

#[derive(Debug, Clone)]
enum FlightOp {
    Join(u8),
    Land(u8),
}

fn flight_op_strategy() -> impl Strategy<Value = FlightOp> {
    prop_oneof![
        (0u8..8).prop_map(FlightOp::Join),
        (0u8..8).prop_map(FlightOp::Land),
    ]
}

fn bindings_strategy() -> impl Strategy<Value = BTreeMap<String, Vec<u8>>> {
    prop::collection::btree_map(
        "[a-z0-9_.-]{1,12}",
        prop::collection::vec(any::<u8>(), 0..24),
        0..8,
    )
}

fn sign_raw_blob(blob: Vec<u8>, key: &SigningKey) -> SignedSnapshot {
    let digest = *blake3::hash(&blob).as_bytes();
    let mut message = SNAPSHOT_SIGNING_CONTEXT.to_vec();
    message.extend_from_slice(&digest);
    let signature = key.sign(&message).to_bytes();
    SignedSnapshot {
        blob,
        digest,
        signature,
    }
}

proptest! {
    #[test]
    fn refresh_at_is_deterministic_saturating_and_within_jitter_window(
        granted_at in any::<u64>(),
        ttl_ms in any::<u64>(),
        requester in any::<[u8; 32]>(),
        name in prop::collection::vec(any::<u8>(), 0..48),
    ) {
        let first = refresh_at(granted_at, ttl_ms, &requester, &name);
        let second = refresh_at(granted_at, ttl_ms, &requester, &name);
        prop_assert_eq!(first, second);
        prop_assert!(first >= granted_at);

        if ttl_ms <= 1 {
            prop_assert_eq!(first, granted_at);
        } else {
            let centre = u128::from(ttl_ms) * u128::from(REFRESH_CENTRE_PER_MILLE) / 1000;
            let spread = centre * u128::from(JITTER_PER_MILLE) / 1000;
            let min_delay = centre.saturating_sub(spread).min(u128::from(ttl_ms - 1));
            let max_delay = (centre + spread).min(u128::from(ttl_ms - 1));
            let expected_min = granted_at.saturating_add(u64::try_from(min_delay).unwrap_or(u64::MAX));
            let expected_max = granted_at.saturating_add(u64::try_from(max_delay).unwrap_or(u64::MAX));
            prop_assert!(first >= expected_min);
            prop_assert!(first <= expected_max);
            if let Some(expiry) = granted_at.checked_add(ttl_ms) {
                prop_assert!(first < expiry);
            }
        }
    }

    #[test]
    fn singleflight_matches_fifo_leader_waiter_model(
        ops in prop::collection::vec(flight_op_strategy(), 1..64),
    ) {
        let mut sf = Singleflight::<u8>::new();
        let mut model: BTreeMap<u8, Vec<u64>> = BTreeMap::new();
        let mut seen_waiters: BTreeSet<u64> = BTreeSet::new();
        let mut last_waiter: Option<u64> = None;

        for op in ops {
            match op {
                FlightOp::Join(key) => {
                    let actual = sf.join(&key);
                    if let Some(waiters) = model.get_mut(&key) {
                        match actual {
                            Flight::Wait(id) => {
                                prop_assert!(seen_waiters.insert(id));
                                if let Some(prev) = last_waiter {
                                    prop_assert!(id > prev);
                                }
                                last_waiter = Some(id);
                                waiters.push(id);
                            }
                            Flight::Lead => {
                                prop_assert!(false, "expected Wait for in-flight key");
                            }
                        }
                    } else {
                        prop_assert_eq!(actual, Flight::Lead);
                        model.insert(key, Vec::new());
                    }
                }
                FlightOp::Land(key) => {
                    let actual = sf.land(&key);
                    let expected = model.remove(&key).unwrap_or_default();
                    prop_assert_eq!(actual, expected);
                }
            }

            prop_assert_eq!(sf.len(), model.len());
            prop_assert_eq!(sf.is_empty(), model.is_empty());
            for probe in 0u8..8 {
                prop_assert_eq!(sf.in_flight(&probe), model.contains_key(&probe));
            }
        }
    }

    #[test]
    fn offline_answer_badges_exact_lease_boundary_and_clock_skew(
        value in prop::collection::vec(any::<u8>(), 0..32),
        verified_at in any::<u64>(),
        ttl_ms in any::<u64>(),
        now in any::<u64>(),
    ) {
        prop_assert_eq!(offline_answer::<Vec<u8>>(None, now), None);

        let verified = Verified {
            value: value.clone(),
            verified_at,
            ttl_ms,
        };
        let answer = offline_answer(Some(&verified), now).unwrap();
        prop_assert_eq!(answer.value, value);

        let expected_age = now.saturating_sub(verified_at);
        if expected_age < ttl_ms {
            prop_assert_eq!(answer.staleness, Staleness::WithinLease { age_ms: expected_age });
        } else {
            prop_assert_eq!(answer.staleness, Staleness::Stale { age_ms: expected_age });
        }
    }

    #[test]
    fn snapshot_holder_admits_strictly_increasing_generations_and_rejects_stale(
        key_seed in any::<[u8; 32]>(),
        registry in "[a-z0-9.-]{1,16}",
        gen1 in 0u64..(u64::MAX - 2),
        step in 1u64..1_000,
        bindings1 in bindings_strategy(),
        bindings2 in bindings_strategy(),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let mut holder = SnapshotHolder::new(registry.clone(), key.verifying_key());
        prop_assert_eq!(holder.held(), None);

        let snap1 = NamespaceSnapshot {
            registry: registry.clone(),
            generation: gen1,
            bindings: bindings1,
        };
        let signed1 = snap1.sign(&key).unwrap();
        prop_assert!(signed1.blob.len() <= MAX_SNAPSHOT_BYTES);
        prop_assert_eq!(holder.admit(&signed1.digest, &signed1), Ok(&snap1));
        prop_assert_eq!(holder.held(), Some(&snap1));

        // Same generation must be refused without mutating held state.
        prop_assert_eq!(
            holder.admit(&signed1.digest, &signed1),
            Err(SnapshotError::NotNewer)
        );
        prop_assert_eq!(holder.held(), Some(&snap1));

        let gen2 = gen1.saturating_add(step);
        if gen2 > gen1 {
            let snap2 = NamespaceSnapshot {
                registry,
                generation: gen2,
                bindings: bindings2,
            };
            let signed2 = snap2.sign(&key).unwrap();
            prop_assert_eq!(holder.admit(&signed2.digest, &signed2), Ok(&snap2));
            prop_assert_eq!(holder.held(), Some(&snap2));

            // Older generation must also be refused without rollback.
            prop_assert_eq!(
                holder.admit(&signed1.digest, &signed1),
                Err(SnapshotError::NotNewer)
            );
            prop_assert_eq!(holder.held(), Some(&snap2));
        }
    }

    #[test]
    fn snapshot_holder_refuses_tamper_forged_key_wrong_registry_and_malformed_cbor(
        key_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        registry in "[a-z]{2,10}",
        generation in any::<u64>(),
        bindings in bindings_strategy(),
        flip_idx in 0usize..64,
    ) {
        prop_assume!(key_seed != other_seed);
        let key = SigningKey::from_bytes(&key_seed);
        let other = SigningKey::from_bytes(&other_seed);
        let mut holder = SnapshotHolder::new(registry.clone(), key.verifying_key());

        let snap = NamespaceSnapshot {
            registry: registry.clone(),
            generation,
            bindings,
        };
        let signed = snap.sign(&key).unwrap();

        // 1. Wrong expected digest -> DigestMismatch
        let mut wrong_expected = signed.digest;
        wrong_expected[flip_idx % 32] ^= 0x01;
        prop_assert_eq!(
            holder.admit(&wrong_expected, &signed),
            Err(SnapshotError::DigestMismatch)
        );

        // 2. Single-byte blob tamper -> DigestMismatch
        let mut tampered_blob = signed.clone();
        let idx = flip_idx % tampered_blob.blob.len();
        tampered_blob.blob[idx] ^= 0x01;
        prop_assert_eq!(
            holder.admit(&signed.digest, &tampered_blob),
            Err(SnapshotError::DigestMismatch)
        );

        // 3. Signature bit flip -> BadSignature
        let mut tampered_sig = signed.clone();
        tampered_sig.signature[flip_idx % 64] ^= 0x01;
        prop_assert_eq!(
            holder.admit(&tampered_sig.digest, &tampered_sig),
            Err(SnapshotError::BadSignature)
        );

        // 4. Signed with different key -> BadSignature
        let forged = snap.sign(&other).unwrap();
        prop_assert_eq!(
            holder.admit(&forged.digest, &forged),
            Err(SnapshotError::BadSignature)
        );

        // 5. Wrong registry -> WrongRegistry
        let foreign = NamespaceSnapshot {
            registry: format!("{registry}-other"),
            generation,
            bindings: BTreeMap::new(),
        };
        let signed_foreign = foreign.sign(&key).unwrap();
        prop_assert_eq!(
            holder.admit(&signed_foreign.digest, &signed_foreign),
            Err(SnapshotError::WrongRegistry)
        );

        // 6. Malformed snapshot schema (wrong version) signed by trusted key -> Malformed
        let bad_version = Value::Array(vec![
            Value::UInt(SNAPSHOT_VERSION + 1),
            Value::Text(registry.clone()),
            Value::UInt(generation),
            Value::Array(Vec::new()),
        ]);
        let bad_blob = encode_canonical(&bad_version).unwrap();
        let signed_bad = sign_raw_blob(bad_blob, &key);
        prop_assert_eq!(
            holder.admit(&signed_bad.digest, &signed_bad),
            Err(SnapshotError::Malformed)
        );

        // 7. Unsorted/duplicate binding names signed by trusted key -> Malformed
        let dup_bindings = Value::Array(vec![
            Value::UInt(SNAPSHOT_VERSION),
            Value::Text(registry),
            Value::UInt(generation),
            Value::Array(vec![
                Value::Array(vec![Value::Text("b".to_owned()), Value::Bytes(vec![1])]),
                Value::Array(vec![Value::Text("a".to_owned()), Value::Bytes(vec![2])]),
            ]),
        ]);
        let unsorted_blob = encode_canonical(&dup_bindings).unwrap();
        let signed_unsorted = sign_raw_blob(unsorted_blob, &key);
        prop_assert_eq!(
            holder.admit(&signed_unsorted.digest, &signed_unsorted),
            Err(SnapshotError::Malformed)
        );

        prop_assert_eq!(holder.held(), None);
    }
}

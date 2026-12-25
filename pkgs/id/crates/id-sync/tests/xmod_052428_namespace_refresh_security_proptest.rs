//! Security and boundary property-based tests for `id_sync::namespace_refresh`.
//!
//! Complementary to `audit_035245_namespace_refresh_proptest`: covers
//! `SnapshotHolder::admit` error precedence (`TooLarge`, `DigestMismatch`,
//! `BadSignature`, `Malformed`, `WrongRegistry`, `NotNewer`), blob and
//! signature bit-flip tampering, validly signed malformed CBOR (wrong version,
//! duplicate or unsorted binding keys, non-array root), generation `0` and
//! `u64::MAX` boundary admissions, `NamespaceSnapshot::sign` determinism, and
//! arbitrary interleaved `Singleflight` operation sequences.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::{Signer as _, SigningKey};
use id_core::canonical_cbor::{Value, encode_canonical};
use id_sync::namespace_refresh::{
    Flight, MAX_SNAPSHOT_BYTES, NamespaceSnapshot, SNAPSHOT_VERSION, SignedSnapshot, Singleflight,
    SnapshotError, SnapshotHolder,
};
use proptest::prelude::*;

fn sign_raw_blob(blob: Vec<u8>, key: &SigningKey) -> SignedSnapshot {
    let digest = *blake3::hash(&blob).as_bytes();
    let mut msg = b"id-sync/namespace-snapshot/v1\0".to_vec();
    msg.extend_from_slice(&digest);
    let signature = key.sign(&msg).to_bytes();
    SignedSnapshot {
        blob,
        digest,
        signature,
    }
}

#[test]
fn snapshot_holder_rejects_oversized_blob_before_digest_or_signature() {
    let sk = SigningKey::from_bytes(&[7u8; 32]);
    let mut holder = SnapshotHolder::new("reg.example".to_owned(), sk.verifying_key());
    let oversized = SignedSnapshot {
        blob: vec![0u8; MAX_SNAPSHOT_BYTES + 1],
        digest: [0u8; 32],
        signature: [0u8; 64],
    };
    assert_eq!(
        holder.admit(&[1u8; 32], &oversized),
        Err(SnapshotError::TooLarge)
    );
    assert_eq!(holder.held(), None);

    for err in [
        SnapshotError::TooLarge,
        SnapshotError::DigestMismatch,
        SnapshotError::BadSignature,
        SnapshotError::Malformed,
        SnapshotError::WrongRegistry,
        SnapshotError::NotNewer,
    ] {
        assert!(!err.to_string().is_empty());
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn sign_is_deterministic_and_bitflips_fail_with_expected_error_precedence(
        registry in "[a-z0-9.-]{1,16}",
        generation in any::<u64>(),
        entries in prop::collection::btree_map("[a-z]{1,8}", prop::collection::vec(any::<u8>(), 0..=24), 0..=6),
        key_seed in 1u8..=250u8,
        blob_idx in any::<usize>(),
        sig_idx in 0usize..64usize,
        bit_mask in 1u8..=255u8,
    ) {
        let sk = SigningKey::from_bytes(&[key_seed; 32]);
        let snap = NamespaceSnapshot {
            registry: registry.clone(),
            generation,
            bindings: entries,
        };
        let signed_a = snap.sign(&sk).unwrap();
        let signed_b = snap.sign(&sk).unwrap();
        prop_assert_eq!(&signed_a, &signed_b);
        prop_assert_eq!(*blake3::hash(&signed_a.blob).as_bytes(), signed_a.digest);

        let mut holder = SnapshotHolder::new(registry, sk.verifying_key());

        // Flipping any byte in the blob without updating digest yields DigestMismatch.
        let mut bad_blob = signed_a.clone();
        let pos = blob_idx % bad_blob.blob.len();
        bad_blob.blob[pos] ^= bit_mask;
        prop_assert_eq!(
            holder.admit(&signed_a.digest, &bad_blob),
            Err(SnapshotError::DigestMismatch)
        );
        prop_assert_eq!(holder.held(), None);

        // Flipping any byte in the signature with valid digest yields BadSignature.
        let mut bad_sig = signed_a.clone();
        bad_sig.signature[sig_idx] ^= bit_mask;
        prop_assert_eq!(
            holder.admit(&signed_a.digest, &bad_sig),
            Err(SnapshotError::BadSignature)
        );
        prop_assert_eq!(holder.held(), None);

        // Original signed snapshot is admitted cleanly (including generation == 0 or u64::MAX).
        let admitted = holder.admit(&signed_a.digest, &signed_a).unwrap().clone();
        prop_assert_eq!(&admitted, &snap);
        prop_assert_eq!(holder.held(), Some(&snap));
    }

    #[test]
    fn validly_signed_malformed_cbor_snapshots_are_rejected_without_mutation(
        registry in "[a-z0-9.-]{1,16}",
        bad_version in any::<u64>().prop_filter("not SNAPSHOT_VERSION", |&v| v != SNAPSHOT_VERSION),
        generation in any::<u64>(),
        name_a in "[a-z]{1,8}",
        name_b in "[a-z]{1,8}",
        val_a in prop::collection::vec(any::<u8>(), 0..=16),
        val_b in prop::collection::vec(any::<u8>(), 0..=16),
        key_seed in 1u8..=250u8,
    ) {
        let sk = SigningKey::from_bytes(&[key_seed; 32]);
        let mut holder = SnapshotHolder::new(registry.clone(), sk.verifying_key());

        // 1. Wrong SNAPSHOT_VERSION.
        let wrong_ver_val = Value::Array(vec![
            Value::UInt(bad_version),
            Value::Text(registry.clone()),
            Value::UInt(generation),
            Value::Array(Vec::new()),
        ]);
        let wrong_ver = sign_raw_blob(encode_canonical(&wrong_ver_val).unwrap(), &sk);
        prop_assert_eq!(
            holder.admit(&wrong_ver.digest, &wrong_ver),
            Err(SnapshotError::Malformed)
        );
        prop_assert_eq!(holder.held(), None);

        // 2. Duplicate or reverse-sorted binding names violate strict ascending uniqueness.
        let (first, second) = if name_a >= name_b {
            (name_a, name_b)
        } else {
            (name_b, name_a)
        };
        let bad_order_val = Value::Array(vec![
            Value::UInt(SNAPSHOT_VERSION),
            Value::Text(registry),
            Value::UInt(generation),
            Value::Array(vec![
                Value::Array(vec![Value::Text(first), Value::Bytes(val_a)]),
                Value::Array(vec![Value::Text(second), Value::Bytes(val_b)]),
            ]),
        ]);
        let bad_order = sign_raw_blob(encode_canonical(&bad_order_val).unwrap(), &sk);
        prop_assert_eq!(
            holder.admit(&bad_order.digest, &bad_order),
            Err(SnapshotError::Malformed)
        );
        prop_assert_eq!(holder.held(), None);

        // 3. Non-array root CBOR value.
        let non_array = sign_raw_blob(encode_canonical(&Value::UInt(generation)).unwrap(), &sk);
        prop_assert_eq!(
            holder.admit(&non_array.digest, &non_array),
            Err(SnapshotError::Malformed)
        );
        prop_assert_eq!(holder.held(), None);
    }

    #[test]
    fn generation_zero_and_u64_max_boundary_transitions_hold(
        registry in "[a-z0-9.-]{1,16}",
        any_gen in any::<u64>(),
        key_seed in 1u8..=250u8,
    ) {
        let sk = SigningKey::from_bytes(&[key_seed; 32]);
        let mut holder = SnapshotHolder::new(registry.clone(), sk.verifying_key());

        let gen0 = NamespaceSnapshot {
            registry: registry.clone(),
            generation: 0,
            bindings: BTreeMap::new(),
        };
        let signed0 = gen0.sign(&sk).unwrap();
        prop_assert_eq!(holder.admit(&signed0.digest, &signed0), Ok(&gen0));
        prop_assert_eq!(holder.admit(&signed0.digest, &signed0), Err(SnapshotError::NotNewer));

        let gen_max = NamespaceSnapshot {
            registry: registry.clone(),
            generation: u64::MAX,
            bindings: BTreeMap::new(),
        };
        let signed_max = gen_max.sign(&sk).unwrap();
        prop_assert_eq!(holder.admit(&signed_max.digest, &signed_max), Ok(&gen_max));

        let probe = NamespaceSnapshot {
            registry,
            generation: any_gen,
            bindings: BTreeMap::new(),
        };
        let signed_probe = probe.sign(&sk).unwrap();
        prop_assert_eq!(
            holder.admit(&signed_probe.digest, &signed_probe),
            Err(SnapshotError::NotNewer)
        );
        prop_assert_eq!(holder.held(), Some(&gen_max));
    }

    #[test]
    fn singleflight_interleaved_ops_preserve_global_waiter_uniqueness_and_counts(
        ops in prop::collection::vec((any::<bool>(), 0u8..6u8), 0..=48),
    ) {
        let mut sf: Singleflight<u8> = Singleflight::new();
        let mut model: BTreeMap<u8, Vec<u64>> = BTreeMap::new();
        let mut seen_waiters: BTreeSet<u64> = BTreeSet::new();
        let mut last_waiter: Option<u64> = None;

        for (is_join, key) in ops {
            if is_join {
                let flight = sf.join(&key);
                if let Some(waiters) = model.get_mut(&key) {
                    match flight {
                        Flight::Wait(id) => {
                            prop_assert!(seen_waiters.insert(id));
                            if let Some(prev) = last_waiter {
                                prop_assert!(id > prev);
                            }
                            last_waiter = Some(id);
                            waiters.push(id);
                        }
                        Flight::Lead => prop_assert!(false, "expected Flight::Wait for active key"),
                    }
                } else {
                    prop_assert_eq!(flight, Flight::Lead);
                    model.insert(key, Vec::new());
                }
            } else {
                let landed = sf.land(&key);
                let expected = model.remove(&key).unwrap_or_default();
                prop_assert_eq!(landed, expected);
            }

            prop_assert_eq!(sf.len(), model.len());
            prop_assert_eq!(sf.is_empty(), model.is_empty());
            prop_assert_eq!(sf.in_flight(&key), model.contains_key(&key));
        }
    }
}

//! Complementary property-based tests for `id_sync::namespace_refresh` (#22006).
//!
//! Covers `refresh_at` determinism, translation equivariance, short-TTL and
//! near-`u64::MAX` boundaries; `Singleflight` multi-key FIFO waiter ordering and
//! re-entry; `offline_answer` staleness transitions and backward clock skew; and
//! `NamespaceSnapshot` / `SnapshotHolder` deterministic signing, monotonic
//! generation admission, error precedence, state preservation on refusal, and
//! validly-signed malformed CBOR rejection.

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::{Signer as _, SigningKey};
use id_core::canonical_cbor::{Value, encode_canonical};
use id_sync::namespace_refresh::{
    Flight, JITTER_PER_MILLE, NamespaceSnapshot, REFRESH_CENTRE_PER_MILLE, SNAPSHOT_VERSION,
    SignedSnapshot, Singleflight, SnapshotError, SnapshotHolder, Staleness, Verified,
    offline_answer, refresh_at,
};
use proptest::prelude::*;

const SIGNING_CONTEXT: &[u8] = b"id-sync/namespace-snapshot/v1\0";

fn sign_raw_blob(blob: Vec<u8>, key: &SigningKey) -> SignedSnapshot {
    let digest = *blake3::hash(&blob).as_bytes();
    let mut msg = SIGNING_CONTEXT.to_vec();
    msg.extend_from_slice(&digest);
    let signature = key.sign(&msg).to_bytes();
    SignedSnapshot {
        blob,
        digest,
        signature,
    }
}

fn arb_bindings() -> impl Strategy<Value = BTreeMap<String, Vec<u8>>> {
    prop::collection::btree_map(
        "[a-z0-9_-]{1,12}",
        prop::collection::vec(any::<u8>(), 0..=24),
        0..=8,
    )
}

proptest! {
    #[test]
    fn prop_refresh_at_determinism_translation_and_boundaries(
        granted_at in 0u64..=1_000_000_000,
        delta in 0u64..=1_000_000_000,
        ttl_ms in 0u64..=10_000_000,
        requester in any::<[u8; 32]>(),
        name in prop::collection::vec(any::<u8>(), 0..=48),
    ) {
        let t1 = refresh_at(granted_at, ttl_ms, &requester, &name);
        let t2 = refresh_at(granted_at, ttl_ms, &requester, &name);
        prop_assert_eq!(t1, t2);

        // Translation equivariance when granted_at + delta + ttl_ms does not saturate.
        let shifted = refresh_at(granted_at + delta, ttl_ms, &requester, &name);
        prop_assert_eq!(shifted, t1 + delta);

        // Exact jitter window check using the published per-mille constants.
        let centre = u128::from(ttl_ms) * u128::from(REFRESH_CENTRE_PER_MILLE) / 1000;
        let spread = centre * u128::from(JITTER_PER_MILLE) / 1000;
        let latest = u128::from(ttl_ms.saturating_sub(1));
        let delay = u128::from(t1 - granted_at);
        let min_delay = centre.saturating_sub(spread).min(latest);
        let max_delay = centre.saturating_add(spread).min(latest);
        prop_assert!(delay >= min_delay);
        prop_assert!(delay <= max_delay);

        // Short-TTL boundaries clamp cleanly to granted_at.
        prop_assert_eq!(refresh_at(granted_at, 0, &requester, &name), granted_at);
        prop_assert_eq!(refresh_at(granted_at, 1, &requester, &name), granted_at);

        // Near-u64::MAX saturates without panic.
        let near_max = refresh_at(u64::MAX, ttl_ms, &requester, &name);
        prop_assert_eq!(near_max, u64::MAX);
    }

    #[test]
    fn prop_singleflight_multi_key_fifo_and_reentry(
        ops in prop::collection::vec((any::<bool>(), 0u8..8), 1..=64),
    ) {
        let mut sf = Singleflight::<u8>::new();
        let mut model: BTreeMap<u8, Vec<u64>> = BTreeMap::new();
        let mut expected_next_waiter = 0u64;

        prop_assert!(sf.is_empty());
        prop_assert_eq!(sf.len(), 0);

        for (is_join, key) in ops {
            if is_join {
                let flight = sf.join(&key);
                if let Some(waiters) = model.get_mut(&key) {
                    prop_assert_eq!(flight, Flight::Wait(expected_next_waiter));
                    waiters.push(expected_next_waiter);
                    expected_next_waiter += 1;
                } else {
                    prop_assert_eq!(flight, Flight::Lead);
                    model.insert(key, Vec::new());
                }
                prop_assert!(sf.in_flight(&key));
            } else {
                let landed = sf.land(&key);
                let expected = model.remove(&key).unwrap_or_default();
                prop_assert_eq!(landed, expected);
                prop_assert!(!sf.in_flight(&key));
            }
            prop_assert_eq!(sf.len(), model.len());
            prop_assert_eq!(sf.is_empty(), model.is_empty());
        }
    }

    #[test]
    fn prop_offline_answer_staleness_and_clock_skew(
        value in "[a-z0-9]{0,16}",
        verified_at in 0u64..=10_000_000,
        ttl_ms in 0u64..=10_000_000,
        now in 0u64..=20_000_000,
    ) {
        prop_assert_eq!(offline_answer::<String>(None, now), None);

        let last = Verified {
            value: value.clone(),
            verified_at,
            ttl_ms,
        };
        let answer = offline_answer(Some(&last), now);
        prop_assert!(answer.is_some());
        if let Some(ans) = answer {
            prop_assert_eq!(ans.value, value);
            let expected_age = now.saturating_sub(verified_at);
            if expected_age < ttl_ms {
                prop_assert_eq!(ans.staleness, Staleness::WithinLease { age_ms: expected_age });
            } else {
                prop_assert_eq!(ans.staleness, Staleness::Stale { age_ms: expected_age });
            }
        }
    }

    #[test]
    fn prop_signed_snapshot_deterministic_and_monotonic(
        registry in "[a-z0-9-]{1,12}",
        key_bytes in any::<[u8; 32]>(),
        g1 in 0u64..=1_000_000,
        gap in 1u64..=1_000_000,
        b1 in arb_bindings(),
        b2 in arb_bindings(),
    ) {
        let key = SigningKey::from_bytes(&key_bytes);
        let snap1 = NamespaceSnapshot {
            registry: registry.clone(),
            generation: g1,
            bindings: b1,
        };
        let snap2 = NamespaceSnapshot {
            registry: registry.clone(),
            generation: g1 + gap,
            bindings: b2,
        };

        let signed1a = snap1.sign(&key);
        let signed1b = snap1.sign(&key);
        prop_assert!(signed1a.is_ok());
        prop_assert_eq!(&signed1a, &signed1b);

        let signed2 = snap2.sign(&key);
        prop_assert!(signed2.is_ok());

        if let (Ok(s1), Ok(s2)) = (signed1a, signed2) {
            prop_assert_eq!(s1.digest, *blake3::hash(&s1.blob).as_bytes());
            let mut holder = SnapshotHolder::new(registry, key.verifying_key());
            prop_assert_eq!(holder.held(), None);

            let admitted1 = holder.admit(&s1.digest, &s1);
            prop_assert_eq!(admitted1, Ok(&snap1));
            prop_assert_eq!(holder.held(), Some(&snap1));

            // Re-admitting same generation is refused without mutating state.
            prop_assert_eq!(holder.admit(&s1.digest, &s1), Err(SnapshotError::NotNewer));
            prop_assert_eq!(holder.held(), Some(&snap1));

            // Strictly newer generation advances held snapshot.
            let admitted2 = holder.admit(&s2.digest, &s2);
            prop_assert_eq!(admitted2, Ok(&snap2));
            prop_assert_eq!(holder.held(), Some(&snap2));

            // Older generation is refused without regressing state.
            prop_assert_eq!(holder.admit(&s1.digest, &s1), Err(SnapshotError::NotNewer));
            prop_assert_eq!(holder.held(), Some(&snap2));
        }
    }

    #[test]
    fn prop_snapshot_holder_refusal_modes_preserve_held_state(
        registry in "[a-z]{1,8}",
        key_bytes in any::<[u8; 32]>(),
        other_key_bytes in any::<[u8; 32]>(),
        flip_idx in 0usize..32,
        sig_flip_idx in 0usize..64,
        bindings in arb_bindings(),
    ) {
        prop_assume!(key_bytes != other_key_bytes);

        let key = SigningKey::from_bytes(&key_bytes);
        let other_key = SigningKey::from_bytes(&other_key_bytes);
        let mut holder = SnapshotHolder::new(registry.clone(), key.verifying_key());

        let base = NamespaceSnapshot {
            registry: registry.clone(),
            generation: 10,
            bindings: bindings.clone(),
        };
        let base_signed = base.sign(&key);
        prop_assert!(base_signed.is_ok());

        let next = NamespaceSnapshot {
            registry: registry.clone(),
            generation: 11,
            bindings,
        };
        let next_signed = next.sign(&key);
        prop_assert!(next_signed.is_ok());

        if let (Ok(s_base), Ok(s_next)) = (base_signed, next_signed) {
            prop_assert_eq!(holder.admit(&s_base.digest, &s_base), Ok(&base));

            // 1. Expected digest mismatch.
            let mut bad_expected = s_next.digest;
            bad_expected[flip_idx] ^= 0x01;
            prop_assert_eq!(
                holder.admit(&bad_expected, &s_next),
                Err(SnapshotError::DigestMismatch)
            );
            prop_assert_eq!(holder.held(), Some(&base));

            // 2. Signed digest field mismatch.
            let mut bad_claimed = s_next.clone();
            bad_claimed.digest[flip_idx] ^= 0x80;
            prop_assert_eq!(
                holder.admit(&s_next.digest, &bad_claimed),
                Err(SnapshotError::DigestMismatch)
            );
            prop_assert_eq!(holder.held(), Some(&base));

            // 3. Flipped signature byte.
            let mut bad_sig = s_next.clone();
            bad_sig.signature[sig_flip_idx] ^= 0x01;
            prop_assert_eq!(
                holder.admit(&s_next.digest, &bad_sig),
                Err(SnapshotError::BadSignature)
            );
            prop_assert_eq!(holder.held(), Some(&base));

            // 4. Different signing key.
            let forged = next.sign(&other_key);
            prop_assert!(forged.is_ok());
            if let Ok(s_forged) = forged {
                prop_assert_eq!(
                    holder.admit(&s_forged.digest, &s_forged),
                    Err(SnapshotError::BadSignature)
                );
                prop_assert_eq!(holder.held(), Some(&base));
            }

            // 5. Foreign registry signed by trusted key.
            let foreign = NamespaceSnapshot {
                registry: format!("{registry}-other"),
                generation: 12,
                bindings: BTreeMap::new(),
            };
            let foreign_signed = foreign.sign(&key);
            prop_assert!(foreign_signed.is_ok());
            if let Ok(s_foreign) = foreign_signed {
                prop_assert_eq!(
                    holder.admit(&s_foreign.digest, &s_foreign),
                    Err(SnapshotError::WrongRegistry)
                );
                prop_assert_eq!(holder.held(), Some(&base));
            }
        }
    }

    #[test]
    fn prop_snapshot_holder_rejects_signed_malformed_cbor(
        registry in "[a-z]{1,8}",
        key_bytes in any::<[u8; 32]>(),
        bad_version in 2u64..=100,
        dup_key in "[a-z]{1,6}",
    ) {
        let key = SigningKey::from_bytes(&key_bytes);
        let mut holder = SnapshotHolder::new(registry.clone(), key.verifying_key());

        // Case A: wrong SNAPSHOT_VERSION.
        let wrong_ver = Value::Array(vec![
            Value::UInt(bad_version),
            Value::Text(registry.clone()),
            Value::UInt(1),
            Value::Array(Vec::new()),
        ]);
        if let Ok(blob) = encode_canonical(&wrong_ver) {
            let signed = sign_raw_blob(blob, &key);
            prop_assert_eq!(
                holder.admit(&signed.digest, &signed),
                Err(SnapshotError::Malformed)
            );
            prop_assert_eq!(holder.held(), None);
        }

        // Case B: duplicate binding keys violate strict ascending order.
        let dup_entries = Value::Array(vec![
            Value::UInt(SNAPSHOT_VERSION),
            Value::Text(registry),
            Value::UInt(1),
            Value::Array(vec![
                Value::Array(vec![Value::Text(dup_key.clone()), Value::Bytes(vec![1])]),
                Value::Array(vec![Value::Text(dup_key), Value::Bytes(vec![2])]),
            ]),
        ]);
        if let Ok(blob) = encode_canonical(&dup_entries) {
            let signed = sign_raw_blob(blob, &key);
            prop_assert_eq!(
                holder.admit(&signed.digest, &signed),
                Err(SnapshotError::Malformed)
            );
            prop_assert_eq!(holder.held(), None);
        }
    }
}

#[test]
fn snapshot_error_display_variants_are_distinct_and_non_empty() {
    let variants = [
        SnapshotError::TooLarge,
        SnapshotError::DigestMismatch,
        SnapshotError::BadSignature,
        SnapshotError::Malformed,
        SnapshotError::WrongRegistry,
        SnapshotError::NotNewer,
    ];
    let rendered: BTreeSet<String> = variants.iter().map(ToString::to_string).collect();
    assert_eq!(rendered.len(), variants.len());
    assert!(rendered.iter().all(|s| !s.is_empty()));
}

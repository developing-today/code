//! Property-based tests for `id_sync::namespace_refresh`.
//!
//! Covers `refresh_at` determinism and saturation boundaries, `Singleflight`
//! coalescing lifecycles, `offline_answer` lease/staleness transitions, and
//! `SnapshotHolder` signature, digest, registry, size, and monotonicity checks.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_sync::namespace_refresh::{
    Flight, MAX_SNAPSHOT_BYTES, NamespaceSnapshot, SignedSnapshot, Singleflight, SnapshotError,
    SnapshotHolder, Staleness, Verified, offline_answer, refresh_at,
};
use proptest::prelude::*;

#[test]
fn refresh_at_handles_zero_and_saturating_boundaries() {
    let requester = [3u8; 32];
    assert_eq!(refresh_at(42, 0, &requester, b"reg"), 42);
    assert_eq!(refresh_at(u64::MAX, 10_000, &requester, b"reg"), u64::MAX);
}

#[test]
fn snapshot_holder_rejects_oversized_blob_without_mutating_state() {
    let key = SigningKey::from_bytes(&[9u8; 32]);
    let mut holder = SnapshotHolder::new("atlas".to_owned(), key.verifying_key());
    let oversized = SignedSnapshot {
        blob: vec![0u8; MAX_SNAPSHOT_BYTES + 1],
        digest: [0u8; 32],
        signature: [0u8; 64],
    };
    assert_eq!(
        holder.admit(&[0u8; 32], &oversized),
        Err(SnapshotError::TooLarge)
    );
    assert_eq!(holder.held(), None);
}

proptest! {
    #[test]
    fn refresh_at_is_deterministic_and_stays_before_expiry(
        granted_at in 0u64..u64::MAX / 2,
        ttl_ms in 2u64..1_000_000_000u64,
        requester in any::<[u8; 32]>(),
        name in prop::collection::vec(any::<u8>(), 0..32),
    ) {
        let first = refresh_at(granted_at, ttl_ms, &requester, &name);
        let second = refresh_at(granted_at, ttl_ms, &requester, &name);
        prop_assert_eq!(first, second);
        prop_assert!(first >= granted_at);
        prop_assert!(first < granted_at + ttl_ms);
    }

    #[test]
    fn singleflight_coalesces_waiters_and_clears_on_land(
        keys in prop::collection::vec("[a-z]{1,6}", 1..8),
        extra_waiters in prop::collection::vec(0usize..8, 1..8),
    ) {
        let mut flights = Singleflight::<String>::new();
        prop_assert!(flights.is_empty());

        // `Singleflight` hands out waiter tickets from one global
        // counter (`next_waiter`), not a per-key one, so the model
        // tracks the tickets it expects in arrival order.
        let mut next_waiter: u64 = 0;
        let mut expected_waiters: BTreeMap<String, Vec<u64>> = BTreeMap::new();
        for (idx, key) in keys.iter().enumerate() {
            let count = extra_waiters[idx % extra_waiters.len()];
            let entry = expected_waiters.entry(key.clone()).or_insert(Vec::new());
            if entry.is_empty() && !flights.in_flight(key) {
                prop_assert_eq!(flights.join(key), Flight::Lead);
            } else {
                prop_assert_eq!(flights.join(key), Flight::Wait(next_waiter));
                entry.push(next_waiter);
                next_waiter += 1;
            }
            for _ in 0..count {
                prop_assert_eq!(flights.join(key), Flight::Wait(next_waiter));
                entry.push(next_waiter);
                next_waiter += 1;
            }
            prop_assert!(flights.in_flight(key));
        }

        prop_assert_eq!(flights.len(), expected_waiters.len());

        for (key, expected_ids) in expected_waiters {
            let landed = flights.land(&key);
            prop_assert_eq!(landed, expected_ids);
            prop_assert!(!flights.in_flight(&key));
            prop_assert!(flights.land(&key).is_empty());
        }
        prop_assert!(flights.is_empty());
    }

    #[test]
    fn offline_answer_tracks_lease_boundary_and_age(
        value in any::<u64>(),
        verified_at in any::<u64>(),
        ttl_ms in any::<u64>(),
        now in any::<u64>(),
    ) {
        prop_assert_eq!(offline_answer::<u64>(None, now), None);

        let verified = Verified {
            value,
            verified_at,
            ttl_ms,
        };
        let answer = offline_answer(Some(&verified), now).unwrap();
        prop_assert_eq!(answer.value, value);

        let age_ms = now.saturating_sub(verified_at);
        let expires_at = verified_at.saturating_add(ttl_ms);
        if now < expires_at {
            prop_assert_eq!(answer.staleness, Staleness::WithinLease { age_ms });
        } else {
            prop_assert_eq!(answer.staleness, Staleness::Stale { age_ms });
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn snapshot_holder_enforces_monotonicity_signature_digest_and_registry(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        registry in "[a-z0-9_-]{1,12}",
        gen1 in 0u64..10_000,
        delta in 1u64..10_000,
        bindings in prop::collection::btree_map("[a-z]{1,8}", prop::collection::vec(any::<u8>(), 0..16), 0..6),
    ) {
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let mut holder = SnapshotHolder::new(registry.clone(), key_a.verifying_key());

        let snap1 = NamespaceSnapshot {
            registry: registry.clone(),
            generation: gen1,
            bindings: bindings.clone(),
        };
        let signed1 = snap1.sign(&key_a).unwrap();

        // Wrong expected digest is refused without mutating state.
        let mut wrong_digest = signed1.digest;
        wrong_digest[0] ^= 1;
        prop_assert_eq!(
            holder.admit(&wrong_digest, &signed1),
            Err(SnapshotError::DigestMismatch)
        );
        prop_assert_eq!(holder.held(), None);

        // Wrong registry is refused without mutating state.
        let foreign = NamespaceSnapshot {
            registry: format!("{registry}-other"),
            generation: gen1,
            bindings: bindings.clone(),
        }
        .sign(&key_a)
        .unwrap();
        prop_assert_eq!(
            holder.admit(&foreign.digest, &foreign),
            Err(SnapshotError::WrongRegistry)
        );
        prop_assert_eq!(holder.held(), None);

        // Wrong signer is refused when keys differ.
        if key_a.verifying_key() != key_b.verifying_key() {
            let forged = snap1.sign(&key_b).unwrap();
            prop_assert_eq!(
                holder.admit(&forged.digest, &forged),
                Err(SnapshotError::BadSignature)
            );
            prop_assert_eq!(holder.held(), None);
        }

        // Valid snapshot is admitted and replay is refused as NotNewer.
        prop_assert_eq!(holder.admit(&signed1.digest, &signed1).unwrap(), &snap1);
        prop_assert_eq!(
            holder.admit(&signed1.digest, &signed1),
            Err(SnapshotError::NotNewer)
        );

        // Strictly newer generation advances held state.
        let snap2 = NamespaceSnapshot {
            registry,
            generation: gen1 + delta,
            bindings,
        };
        let signed2 = snap2.sign(&key_a).unwrap();
        prop_assert_eq!(holder.admit(&signed2.digest, &signed2).unwrap(), &snap2);
        prop_assert_eq!(
            holder.admit(&signed1.digest, &signed1),
            Err(SnapshotError::NotNewer)
        );
        prop_assert_eq!(holder.held(), Some(&snap2));
    }
}

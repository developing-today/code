//! Property-based tests for `id_sync::namespace_refresh`.
//!
//! Covers `refresh_at` jitter window bounds, determinism, and saturation;
//! `Singleflight` leader/waiter coalescing and landing lifecycles;
//! `offline_answer` lease-boundary staleness classification; and
//! `NamespaceSnapshot` / `SnapshotHolder` signing, admission, monotonicity,
//! and tamper rejection invariants.

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_sync::namespace_refresh::{
    Flight, JITTER_PER_MILLE, NamespaceSnapshot, REFRESH_CENTRE_PER_MILLE, Singleflight,
    SnapshotError, SnapshotHolder, Staleness, Verified, offline_answer, refresh_at,
};
use proptest::prelude::*;

fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn arb_bindings() -> impl Strategy<Value = BTreeMap<String, Vec<u8>>> {
    prop::collection::btree_map(
        "[a-z0-9._-]{1,16}",
        prop::collection::vec(any::<u8>(), 0..32),
        0..8,
    )
}

proptest! {
    #[test]
    fn refresh_at_is_deterministic_and_within_jitter_bounds(
        granted_at in any::<u64>(),
        ttl_ms in any::<u64>(),
        requester in arb_bytes32(),
        name in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let t1 = refresh_at(granted_at, ttl_ms, &requester, &name);
        let t2 = refresh_at(granted_at, ttl_ms, &requester, &name);
        prop_assert_eq!(t1, t2);
        prop_assert!(t1 >= granted_at);

        let centre = u128::from(ttl_ms) * u128::from(REFRESH_CENTRE_PER_MILLE) / 1000;
        let spread = centre * u128::from(JITTER_PER_MILLE) / 1000;
        let min_delay_u128 = centre.saturating_sub(spread);
        let latest_u128 = u128::from(ttl_ms.saturating_sub(1));
        let max_delay_u128 = (centre + spread).min(latest_u128);
        let min_delay = u64::try_from(min_delay_u128.min(latest_u128)).unwrap_or(u64::MAX);
        let max_delay = u64::try_from(max_delay_u128).unwrap_or(u64::MAX);

        prop_assert!(t1 >= granted_at.saturating_add(min_delay));
        prop_assert!(t1 <= granted_at.saturating_add(max_delay));

        if ttl_ms >= 2 {
            if let Some(expiry) = granted_at.checked_add(ttl_ms) {
                prop_assert!(t1 < expiry);
            }
        } else {
            prop_assert_eq!(t1, granted_at);
        }
    }

    #[test]
    fn singleflight_coalesces_waiters_and_releases_on_land(
        key_a in "[a-z]{1,8}",
        key_b in "[a-z]{1,8}",
        waiters_a in 0usize..16usize,
    ) {
        let mut sf: Singleflight<String> = Singleflight::new();
        prop_assert!(sf.is_empty());
        prop_assert_eq!(sf.len(), 0);
        prop_assert!(!sf.in_flight(&key_a));

        // First join leads the flight.
        prop_assert_eq!(sf.join(&key_a), Flight::Lead);
        prop_assert!(sf.in_flight(&key_a));
        prop_assert_eq!(sf.len(), 1);
        prop_assert!(!sf.is_empty());

        // Subsequent joins for the same key wait with strictly increasing IDs.
        let mut expected_ids = Vec::with_capacity(waiters_a);
        for _ in 0..waiters_a {
            match sf.join(&key_a) {
                Flight::Wait(id) => {
                    if let Some(&prev) = expected_ids.last() {
                        prop_assert!(id > prev);
                    }
                    expected_ids.push(id);
                }
                Flight::Lead => prop_assert!(false, "expected Flight::Wait for in-flight key"),
            }
        }

        // Distinct key tracks independently.
        if key_b != key_a {
            prop_assert_eq!(sf.join(&key_b), Flight::Lead);
            prop_assert_eq!(sf.len(), 2);
        }

        // Landing releases all waiters in order and clears the flight.
        let released = sf.land(&key_a);
        prop_assert_eq!(released, expected_ids);
        prop_assert!(!sf.in_flight(&key_a));

        // Landing again on an absent key returns empty.
        prop_assert!(sf.land(&key_a).is_empty());

        // A new join after landing leads a fresh flight.
        prop_assert_eq!(sf.join(&key_a), Flight::Lead);
    }

    #[test]
    fn offline_answer_classifies_fresh_and_stale_boundaries(
        value in prop::collection::vec(any::<u8>(), 0..32),
        verified_at in any::<u64>(),
        ttl_ms in any::<u64>(),
        now in any::<u64>(),
    ) {
        let none_ans: Option<_> = offline_answer::<Vec<u8>>(None, now);
        prop_assert!(none_ans.is_none());

        let verified = Verified {
            value: value.clone(),
            verified_at,
            ttl_ms,
        };
        let ans = offline_answer(Some(&verified), now);
        prop_assert!(ans.is_some());
        if let Some(ans) = ans {
            prop_assert_eq!(ans.value, value);
            let expected_age = now.saturating_sub(verified_at);
            if expected_age <= ttl_ms {
                prop_assert_eq!(
                    ans.staleness,
                    Staleness::WithinLease {
                        age_ms: expected_age
                    }
                );
            } else {
                prop_assert_eq!(
                    ans.staleness,
                    Staleness::Stale {
                        age_ms: expected_age
                    }
                );
            }
        }
    }

    #[test]
    fn signed_snapshot_admit_roundtrip_and_monotonic_generation(
        seed in arb_bytes32(),
        registry in "[a-z0-9.-]{1,20}",
        gen1 in 0u64..1_000_000u64,
        delta in 1u64..1_000u64,
        bindings1 in arb_bindings(),
        bindings2 in arb_bindings(),
    ) {
        let signing_key = SigningKey::from_bytes(&seed);
        let verifying_key = signing_key.verifying_key();
        let mut holder = SnapshotHolder::new(registry.clone(), verifying_key);
        prop_assert!(holder.held().is_none());

        let snap1 = NamespaceSnapshot {
            registry: registry.clone(),
            generation: gen1,
            bindings: bindings1,
        };
        let signed1 = match snap1.sign(&signing_key) {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "sign failed: {err:?}");
                return Ok(());
            }
        };

        let admitted1 = holder.admit(&signed1.digest, &signed1);
        prop_assert_eq!(admitted1, Ok(&snap1));
        prop_assert_eq!(holder.held(), Some(&snap1));

        // Same generation is rejected as NotNewer.
        prop_assert_eq!(
            holder.admit(&signed1.digest, &signed1),
            Err(SnapshotError::NotNewer)
        );

        // Strictly newer generation succeeds and replaces held().
        let snap2 = NamespaceSnapshot {
            registry,
            generation: gen1.saturating_add(delta),
            bindings: bindings2,
        };
        let signed2 = match snap2.sign(&signing_key) {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "sign failed: {err:?}");
                return Ok(());
            }
        };
        let admitted2 = holder.admit(&signed2.digest, &signed2);
        prop_assert_eq!(admitted2, Ok(&snap2));
        prop_assert_eq!(holder.held(), Some(&snap2));

        // Older generation is rejected as NotNewer.
        prop_assert_eq!(
            holder.admit(&signed1.digest, &signed1),
            Err(SnapshotError::NotNewer)
        );
    }

    #[test]
    fn snapshot_holder_rejects_tampered_digest_signature_key_and_registry(
        seed_a in arb_bytes32(),
        seed_b in arb_bytes32(),
        registry in "[a-z0-9]{1,12}",
        generation in 1u64..10_000u64,
        bindings in arb_bindings(),
    ) {
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let snap = NamespaceSnapshot {
            registry: registry.clone(),
            generation,
            bindings,
        };
        let signed = match snap.sign(&key_a) {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "sign failed: {err:?}");
                return Ok(());
            }
        };

        // 1. Mismatched expected digest -> DigestMismatch.
        let mut holder = SnapshotHolder::new(registry.clone(), key_a.verifying_key());
        let mut bad_digest = signed.digest;
        bad_digest[0] ^= 0xFF;
        prop_assert_eq!(
            holder.admit(&bad_digest, &signed),
            Err(SnapshotError::DigestMismatch)
        );
        prop_assert!(holder.held().is_none());

        // 2. Corrupted signature -> BadSignature.
        let mut bad_sig = signed.clone();
        bad_sig.signature[0] ^= 0xFF;
        prop_assert_eq!(
            holder.admit(&bad_sig.digest, &bad_sig),
            Err(SnapshotError::BadSignature)
        );

        // 3. Wrong verifying key -> BadSignature (when keys differ).
        if key_a.verifying_key() != key_b.verifying_key() {
            let mut other_key_holder = SnapshotHolder::new(registry.clone(), key_b.verifying_key());
            prop_assert_eq!(
                other_key_holder.admit(&signed.digest, &signed),
                Err(SnapshotError::BadSignature)
            );
        }

        // 4. Wrong registry name -> WrongRegistry.
        let wrong_registry = format!("{registry}-other");
        let mut wrong_reg_holder = SnapshotHolder::new(wrong_registry, key_a.verifying_key());
        prop_assert_eq!(
            wrong_reg_holder.admit(&signed.digest, &signed),
            Err(SnapshotError::WrongRegistry)
        );
    }
}

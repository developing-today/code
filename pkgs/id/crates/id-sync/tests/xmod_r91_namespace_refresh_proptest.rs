//! Property-based tests for `id_sync::namespace_refresh`.
//!
//! Covers deterministic jittered refresh bounds (`refresh_at`), singleflight
//! leader/waiter FIFO coordination (`Singleflight`), offline fallback staleness
//! badges (`offline_answer`), and signed namespace snapshot verification and
//! monotonic generation admission (`NamespaceSnapshot`, `SnapshotHolder`).

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_sync::namespace_refresh::{
    Flight, JITTER_PER_MILLE, NamespaceSnapshot, REFRESH_CENTRE_PER_MILLE, Singleflight,
    SnapshotError, SnapshotHolder, Staleness, Verified, offline_answer, refresh_at,
};
use proptest::prelude::*;

fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
    any::<[u8; 32]>()
}

fn arb_ident() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._-]{1,20}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_refresh_at_is_deterministic_and_strictly_bounded(
        granted_at in 0u64..1_000_000_000,
        ttl_ms in 2u64..1_000_000_000,
        requester in arb_bytes32(),
        name in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        let t1 = refresh_at(granted_at, ttl_ms, &requester, &name);
        let t2 = refresh_at(granted_at, ttl_ms, &requester, &name);
        prop_assert_eq!(t1, t2);
        prop_assert!(t1 >= granted_at);
        prop_assert!(t1 < granted_at.saturating_add(ttl_ms));

        let centre = u128::from(ttl_ms) * u128::from(REFRESH_CENTRE_PER_MILLE) / 1000;
        let spread = centre * u128::from(JITTER_PER_MILLE) / 1000;
        let min_delay = u64::try_from(centre.saturating_sub(spread)).unwrap_or(0);
        let max_delay = u64::try_from((centre + spread).min(u128::from(ttl_ms - 1))).unwrap_or(u64::MAX);
        prop_assert!(t1 >= granted_at.saturating_add(min_delay));
        prop_assert!(t1 <= granted_at.saturating_add(max_delay));
    }

    #[test]
    fn prop_singleflight_leads_once_and_preserves_waiter_fifo(
        keys in prop::collection::vec(arb_ident(), 1..=8),
        extra_joins in 1usize..=6,
    ) {
        let mut sf = Singleflight::<String>::new();
        prop_assert!(sf.is_empty());

        for key in &keys {
            let first = sf.join(key);
            if sf.in_flight(key) {
                if first == Flight::Lead {
                    let mut waiters = Vec::new();
                    for _ in 0..extra_joins {
                        match sf.join(key) {
                            Flight::Wait(id) => waiters.push(id),
                            Flight::Lead => {
                                prop_assert!(false, "second join for in-flight key must wait");
                            }
                        }
                    }
                    let landed = sf.land(key);
                    prop_assert_eq!(landed, waiters);
                    prop_assert!(!sf.in_flight(key));
                    // Landing again is idempotent and empty.
                    prop_assert!(sf.land(key).is_empty());
                    // Re-joining after landing leads a fresh flight.
                    prop_assert_eq!(sf.join(key), Flight::Lead);
                    let _ = sf.land(key);
                }
            }
        }
        prop_assert!(sf.is_empty());
        prop_assert_eq!(sf.len(), 0);
    }

    #[test]
    fn prop_offline_answer_badges_within_lease_vs_stale(
        value in prop::collection::vec(any::<u8>(), 0..=32),
        verified_at in 0u64..100_000,
        ttl_ms in 1u64..100_000,
        now in 0u64..200_000,
    ) {
        let none_ans: Option<_> = offline_answer::<Vec<u8>>(None, now);
        prop_assert!(none_ans.is_none());

        let verified = Verified {
            value: value.clone(),
            verified_at,
            ttl_ms,
        };
        let ans = match offline_answer(Some(&verified), now) {
            Some(a) => a,
            None => {
                prop_assert!(false, "expected Some(OfflineAnswer)");
                return Ok(());
            }
        };
        prop_assert_eq!(ans.value, value);
        let expected_age = now.saturating_sub(verified_at);
        if expected_age < ttl_ms {
            prop_assert_eq!(ans.staleness, Staleness::WithinLease { age_ms: expected_age });
        } else {
            prop_assert_eq!(ans.staleness, Staleness::Stale { age_ms: expected_age });
        }
    }

    #[test]
    fn prop_snapshot_holder_verifies_and_enforces_monotonic_generations(
        key_seed in arb_bytes32(),
        other_seed in arb_bytes32(),
        registry in arb_ident(),
        other_registry in arb_ident(),
        gen1 in 1u64..10_000,
        delta in 1u64..10_000,
        entries in prop::collection::btree_map(arb_ident(), prop::collection::vec(any::<u8>(), 0..=32), 0..=8),
        flip_idx in 0usize..64,
    ) {
        prop_assume!(key_seed != other_seed);
        prop_assume!(registry != other_registry);

        let sk = SigningKey::from_bytes(&key_seed);
        let other_sk = SigningKey::from_bytes(&other_seed);
        let mut holder = SnapshotHolder::new(registry.clone(), sk.verifying_key());
        prop_assert!(holder.held().is_none());

        let snap1 = NamespaceSnapshot {
            registry: registry.clone(),
            generation: gen1,
            bindings: entries.clone(),
        };
        let signed1 = match snap1.sign(&sk) {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "sign snap1 failed: {err}");
                return Ok(());
            }
        };

        // Wrong expected digest is refused without mutating held state.
        let mut wrong_digest = signed1.digest;
        wrong_digest[0] ^= 0xFF;
        prop_assert_eq!(
            holder.admit(&wrong_digest, &signed1),
            Err(SnapshotError::DigestMismatch)
        );
        prop_assert!(holder.held().is_none());

        // Flipped signature is refused with BadSignature.
        let mut bad_sig = signed1.clone();
        bad_sig.signature[flip_idx] ^= 0x01;
        prop_assert_eq!(
            holder.admit(&signed1.digest, &bad_sig),
            Err(SnapshotError::BadSignature)
        );
        prop_assert!(holder.held().is_none());

        // Snapshot signed by wrong key is refused with BadSignature.
        let wrong_key_signed = match snap1.sign(&other_sk) {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "sign wrong key failed: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(
            holder.admit(&wrong_key_signed.digest, &wrong_key_signed),
            Err(SnapshotError::BadSignature)
        );

        // Wrong registry signed by trusted key is refused with WrongRegistry.
        let wrong_reg_snap = NamespaceSnapshot {
            registry: other_registry,
            generation: gen1,
            bindings: BTreeMap::new(),
        };
        let wrong_reg_signed = match wrong_reg_snap.sign(&sk) {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "sign wrong_reg failed: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(
            holder.admit(&wrong_reg_signed.digest, &wrong_reg_signed),
            Err(SnapshotError::WrongRegistry)
        );
        prop_assert!(holder.held().is_none());

        // Valid snap1 is admitted.
        prop_assert_eq!(holder.admit(&signed1.digest, &signed1), Ok(&snap1));
        prop_assert_eq!(holder.held(), Some(&snap1));

        // Replaying the same generation is refused with NotNewer.
        prop_assert_eq!(
            holder.admit(&signed1.digest, &signed1),
            Err(SnapshotError::NotNewer)
        );
        prop_assert_eq!(holder.held(), Some(&snap1));

        // A strictly newer generation replaces the held snapshot.
        let snap2 = NamespaceSnapshot {
            registry,
            generation: gen1 + delta,
            bindings: entries,
        };
        let signed2 = match snap2.sign(&sk) {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "sign snap2 failed: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(holder.admit(&signed2.digest, &signed2), Ok(&snap2));
        prop_assert_eq!(holder.held(), Some(&snap2));
    }
}

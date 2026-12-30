//! Property-based tests for `id_sync::namespace_refresh` (#22006).
//!
//! Producer audit batch: Run 207 (`id-sync-audit-193857-namespace-refresh-v1`).
//! Statically audited; awaits consumer compilation and execution.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_sync::namespace_refresh::{
    Flight, JITTER_PER_MILLE, NamespaceSnapshot, REFRESH_CENTRE_PER_MILLE, Singleflight,
    SnapshotError, SnapshotHolder, Staleness, Verified, offline_answer, refresh_at,
};
use proptest::prelude::*;

fn arb_bindings() -> impl Strategy<Value = BTreeMap<String, Vec<u8>>> {
    prop::collection::btree_map(
        "[a-z0-9._-]{1,16}",
        prop::collection::vec(any::<u8>(), 0..=32),
        0..=8,
    )
}

proptest! {
    #[test]
    fn prop_refresh_at_deterministic_and_within_jitter_window(
        granted_at in any::<u64>(),
        ttl_ms in any::<u64>(),
        requester in any::<[u8; 32]>(),
        name in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        let first = refresh_at(granted_at, ttl_ms, &requester, &name);
        let second = refresh_at(granted_at, ttl_ms, &requester, &name);
        prop_assert_eq!(first, second);
        prop_assert!(first >= granted_at);

        if ttl_ms >= 2
            && let Some(expiry) = granted_at.checked_add(ttl_ms)
        {
            prop_assert!(first < expiry);
            let delay = u128::from(first - granted_at);
            let centre = u128::from(ttl_ms) * u128::from(REFRESH_CENTRE_PER_MILLE) / 1000;
            let spread = centre * u128::from(JITTER_PER_MILLE) / 1000;
            let min_delay = centre.saturating_sub(spread);
            let max_delay = (centre + spread).min(u128::from(ttl_ms.saturating_sub(1)));
            prop_assert!(delay >= min_delay);
            prop_assert!(delay <= max_delay);
        }
    }

    #[test]
    fn prop_singleflight_lead_wait_land_lifecycle(
        key in "[a-z]{1,8}",
        other_key in "[a-z]{1,8}",
        waiters in 0_usize..=16_usize,
    ) {
        let mut sf = Singleflight::new();
        prop_assert!(sf.is_empty());
        prop_assert_eq!(sf.len(), 0);
        prop_assert!(sf.land(&key).is_empty());

        prop_assert_eq!(sf.join(&key), Flight::Lead);
        prop_assert!(sf.in_flight(&key));
        prop_assert_eq!(sf.len(), 1);

        let mut expected_ids = Vec::with_capacity(waiters);
        for _ in 0..waiters {
            match sf.join(&key) {
                Flight::Wait(id) => {
                    if let Some(&prev) = expected_ids.last() {
                        prop_assert!(id > prev);
                    }
                    expected_ids.push(id);
                }
                Flight::Lead => prop_assert!(false, "expected Wait while flight is active"),
            }
        }

        if other_key != key {
            prop_assert_eq!(sf.join(&other_key), Flight::Lead);
            prop_assert_eq!(sf.len(), 2);
        }

        let landed = sf.land(&key);
        prop_assert_eq!(landed, expected_ids);
        prop_assert!(!sf.in_flight(&key));

        if other_key != key {
            prop_assert_eq!(sf.len(), 1);
            prop_assert!(sf.land(&other_key).is_empty());
        }
        prop_assert!(sf.is_empty());
    }

    #[test]
    fn prop_offline_answer_staleness_boundary(
        value in prop::collection::vec(any::<u8>(), 0..=32),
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
        let answer = offline_answer(Some(&verified), now).expect("present binding answers");
        prop_assert_eq!(answer.value, value);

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
        prop_assert_eq!(answer.staleness, expected_staleness);
    }

    #[test]
    fn prop_signed_snapshot_admit_and_monotonic_generation(
        registry in "[a-z0-9._-]{1,16}",
        key_seed in any::<[u8; 32]>(),
        gen1 in 0_u64..(u64::MAX - 10_000),
        delta in 1_u64..=10_000_u64,
        bindings1 in arb_bindings(),
        bindings2 in arb_bindings(),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let mut holder = SnapshotHolder::new(registry.clone(), key.verifying_key());
        prop_assert!(holder.held().is_none());

        let snap1 = NamespaceSnapshot {
            registry: registry.clone(),
            generation: gen1,
            bindings: bindings1,
        };
        let signed1 = snap1.sign(&key).expect("snapshot signs");
        let admitted1 = holder
            .admit(&signed1.digest, &signed1)
            .expect("first snapshot admitted");
        prop_assert_eq!(admitted1, &snap1);

        // Same generation must be rejected without mutating held state.
        prop_assert_eq!(
            holder.admit(&signed1.digest, &signed1),
            Err(SnapshotError::NotNewer)
        );
        prop_assert_eq!(holder.held(), Some(&snap1));

        // Strictly newer generation replaces held state.
        let snap2 = NamespaceSnapshot {
            registry,
            generation: gen1 + delta,
            bindings: bindings2,
        };
        let signed2 = snap2.sign(&key).expect("second snapshot signs");
        let admitted2 = holder
            .admit(&signed2.digest, &signed2)
            .expect("newer snapshot admitted");
        prop_assert_eq!(admitted2, &snap2);
        prop_assert_eq!(holder.held(), Some(&snap2));

        // Older generation cannot roll back.
        prop_assert_eq!(
            holder.admit(&signed1.digest, &signed1),
            Err(SnapshotError::NotNewer)
        );
        prop_assert_eq!(holder.held(), Some(&snap2));
    }

    #[test]
    fn prop_signed_snapshot_tamper_and_mismatch_rejected(
        registry in "[a-z]{1,10}",
        key_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        generation in any::<u64>(),
        bindings in arb_bindings(),
        flip_idx in any::<usize>(),
    ) {
        prop_assume!(key_seed != other_seed);
        let key = SigningKey::from_bytes(&key_seed);
        let other_key = SigningKey::from_bytes(&other_seed);
        let mut holder = SnapshotHolder::new(registry.clone(), key.verifying_key());

        let snap = NamespaceSnapshot {
            registry: registry.clone(),
            generation,
            bindings,
        };
        let signed = snap.sign(&key).expect("snapshot signs");

        // Wrong expected digest is rejected.
        let mut wrong_digest = signed.digest;
        wrong_digest[flip_idx % 32] ^= 0x01;
        prop_assert_eq!(
            holder.admit(&wrong_digest, &signed),
            Err(SnapshotError::DigestMismatch)
        );

        // Tampered signature byte is rejected.
        let mut bad_sig = signed.clone();
        bad_sig.signature[flip_idx % 64] ^= 0x01;
        prop_assert_eq!(
            holder.admit(&bad_sig.digest, &bad_sig),
            Err(SnapshotError::BadSignature)
        );

        // Signed with another key is rejected.
        let forged = snap.sign(&other_key).expect("forged snapshot signs");
        prop_assert_eq!(
            holder.admit(&forged.digest, &forged),
            Err(SnapshotError::BadSignature)
        );

        // Wrong registry name is rejected.
        let mut foreign = snap;
        foreign.registry = format!("{registry}-other");
        let foreign_signed = foreign.sign(&key).expect("foreign snapshot signs");
        prop_assert_eq!(
            holder.admit(&foreign_signed.digest, &foreign_signed),
            Err(SnapshotError::WrongRegistry)
        );

        prop_assert!(holder.held().is_none());
    }
}

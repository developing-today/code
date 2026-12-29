//! Property-based tests for `id_sync::namespace_refresh`.
//!
//! Covers `refresh_at` determinism, jitter window, strict pre-expiry guarantee,
//! and saturation safety; `Singleflight` leader/waiter coalescing and arrival
//! ordering; `offline_answer` staleness badge transitions; and `NamespaceSnapshot`
//! / `SnapshotHolder` signing, digest/signature/registry/monotonic-generation
//! admission, and rollback atomicity.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_sync::namespace_refresh::{
    Flight, JITTER_PER_MILLE, NamespaceSnapshot, REFRESH_CENTRE_PER_MILLE, Singleflight,
    SnapshotError, SnapshotHolder, Staleness, Verified, offline_answer, refresh_at,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn refresh_at_is_deterministic_within_jitter_window_and_before_expiry(
        granted_at in 0u64..=(u64::MAX / 2),
        ttl_ms in 2u64..=10_000_000u64,
        requester in any::<[u8; 32]>(),
        name in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        let t1 = refresh_at(granted_at, ttl_ms, &requester, &name);
        let t2 = refresh_at(granted_at, ttl_ms, &requester, &name);
        prop_assert_eq!(t1, t2);
        prop_assert!(t1 >= granted_at);
        prop_assert!(t1 < granted_at + ttl_ms);

        let centre = u128::from(ttl_ms) * u128::from(REFRESH_CENTRE_PER_MILLE) / 1000;
        let spread = centre * u128::from(JITTER_PER_MILLE) / 1000;
        let min_delay = u64::try_from(centre.saturating_sub(spread)).unwrap();
        let max_delay = u64::try_from((centre + spread).min(u128::from(ttl_ms - 1))).unwrap();
        let delay = t1 - granted_at;
        prop_assert!(delay >= min_delay && delay <= max_delay);
    }

    #[test]
    fn refresh_at_saturates_cleanly_at_extreme_timestamps(
        granted_at in any::<u64>(),
        ttl_ms in any::<u64>(),
        requester in any::<[u8; 32]>(),
        name in prop::collection::vec(any::<u8>(), 0..=16),
    ) {
        let t = refresh_at(granted_at, ttl_ms, &requester, &name);
        prop_assert!(t >= granted_at);
        if ttl_ms == 0 || ttl_ms == 1 {
            prop_assert_eq!(t, granted_at);
        }
    }

    #[test]
    fn singleflight_coalesces_waiters_in_arrival_order_and_resets_on_land(
        key_a in "[a-z]{1,8}",
        key_b in "[a-z]{1,8}",
        waiters_a in 0usize..=12usize,
        waiters_b in 0usize..=12usize,
    ) {
        prop_assume!(key_a != key_b);
        let mut sf = Singleflight::new();
        prop_assert!(sf.is_empty());
        prop_assert_eq!(sf.len(), 0);

        prop_assert_eq!(sf.join(&key_a), Flight::Lead);
        prop_assert!(sf.in_flight(&key_a));
        prop_assert_eq!(sf.len(), 1);

        let mut expected_a = Vec::with_capacity(waiters_a);
        for _ in 0..waiters_a {
            match sf.join(&key_a) {
                Flight::Wait(id) => expected_a.push(id),
                Flight::Lead => prop_assert!(false, "second caller must wait"),
            }
        }
        prop_assert!(expected_a.windows(2).all(|w| w[0] < w[1]));

        prop_assert_eq!(sf.join(&key_b), Flight::Lead);
        prop_assert_eq!(sf.len(), 2);
        let mut expected_b = Vec::with_capacity(waiters_b);
        for _ in 0..waiters_b {
            match sf.join(&key_b) {
                Flight::Wait(id) => expected_b.push(id),
                Flight::Lead => prop_assert!(false, "second caller on key_b must wait"),
            }
        }

        prop_assert_eq!(sf.land(&key_a), expected_a);
        prop_assert!(!sf.in_flight(&key_a));
        prop_assert!(sf.in_flight(&key_b));
        // Landing again returns empty.
        prop_assert!(sf.land(&key_a).is_empty());
        // Joining after land starts a fresh flight as leader.
        prop_assert_eq!(sf.join(&key_a), Flight::Lead);

        prop_assert_eq!(sf.land(&key_b), expected_b);
        let _ = sf.land(&key_a);
        prop_assert!(sf.is_empty());
    }

    #[test]
    fn offline_answer_badges_within_lease_vs_stale_accurately(
        value in prop::collection::vec(any::<u8>(), 0..=16),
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
        let ans = offline_answer(Some(&verified), now).unwrap();
        prop_assert_eq!(ans.value, value);

        let expected_age = now.saturating_sub(verified_at);
        if expected_age < ttl_ms {
            prop_assert_eq!(ans.staleness, Staleness::WithinLease { age_ms: expected_age });
        } else {
            prop_assert_eq!(ans.staleness, Staleness::Stale { age_ms: expected_age });
        }
    }

    #[test]
    fn snapshot_holder_admits_monotonic_signed_snapshots_and_rejects_tampering(
        registry in "[a-z0-9.-]{1,16}",
        other_registry in "[a-z0-9.-]{1,16}",
        gen1 in 1u64..=10_000u64,
        gen_delta in 1u64..=10_000u64,
        entries in prop::collection::btree_map("[a-z]{1,8}", prop::collection::vec(any::<u8>(), 0..=32), 0..=8),
        key_seed in 1u8..=250u8,
        wrong_key_seed in 1u8..=250u8,
    ) {
        prop_assume!(registry != other_registry);
        prop_assume!(key_seed != wrong_key_seed);

        let sk = SigningKey::from_bytes(&[key_seed; 32]);
        let wrong_sk = SigningKey::from_bytes(&[wrong_key_seed; 32]);
        let mut holder = SnapshotHolder::new(registry.clone(), sk.verifying_key());
        prop_assert_eq!(holder.held(), None);

        let snap1 = NamespaceSnapshot {
            registry: registry.clone(),
            generation: gen1,
            bindings: entries.clone(),
        };
        let signed1 = snap1.sign(&sk).unwrap();

        // Wrong expected digest is rejected without mutating holder.
        let mut bad_digest = signed1.digest;
        bad_digest[0] ^= 0xff;
        prop_assert_eq!(holder.admit(&bad_digest, &signed1), Err(SnapshotError::DigestMismatch));
        prop_assert_eq!(holder.held(), None);

        // Wrong signer key is rejected with BadSignature.
        let wrong_signed = snap1.sign(&wrong_sk).unwrap();
        prop_assert_eq!(
            holder.admit(&wrong_signed.digest, &wrong_signed),
            Err(SnapshotError::BadSignature)
        );
        prop_assert_eq!(holder.held(), None);

        // Wrong registry name is rejected with WrongRegistry.
        let other_snap = NamespaceSnapshot {
            registry: other_registry,
            generation: gen1,
            bindings: BTreeMap::new(),
        };
        let other_signed = other_snap.sign(&sk).unwrap();
        prop_assert_eq!(
            holder.admit(&other_signed.digest, &other_signed),
            Err(SnapshotError::WrongRegistry)
        );
        prop_assert_eq!(holder.held(), None);

        // Valid snapshot is admitted.
        let admitted = holder.admit(&signed1.digest, &signed1).unwrap().clone();
        prop_assert_eq!(&admitted, &snap1);
        prop_assert_eq!(holder.held(), Some(&snap1));

        // Re-admitting same generation or older generation fails with NotNewer.
        prop_assert_eq!(holder.admit(&signed1.digest, &signed1), Err(SnapshotError::NotNewer));
        let older_snap = NamespaceSnapshot {
            registry: registry.clone(),
            generation: gen1 - 1,
            bindings: BTreeMap::new(),
        };
        let older_signed = older_snap.sign(&sk).unwrap();
        prop_assert_eq!(
            holder.admit(&older_signed.digest, &older_signed),
            Err(SnapshotError::NotNewer)
        );
        prop_assert_eq!(holder.held(), Some(&snap1));

        // Strictly newer generation replaces held snapshot.
        let snap2 = NamespaceSnapshot {
            registry,
            generation: gen1 + gen_delta,
            bindings: entries,
        };
        let signed2 = snap2.sign(&sk).unwrap();
        let admitted2 = holder.admit(&signed2.digest, &signed2).unwrap().clone();
        prop_assert_eq!(&admitted2, &snap2);
        prop_assert_eq!(holder.held(), Some(&snap2));
    }
}

//! Property-based tests for `id_sync::namespace_front` (Run 180, Refs #22006).

use id_sync::namespace_front::{Answer, Fetched, Lookup, ResolverFront, is_current, name_key};
use id_sync::namespace_refresh::Staleness;
use proptest::prelude::*;

proptest! {
    #[test]
    fn name_key_is_deterministic_and_distinct(
        a in prop::collection::vec(any::<u8>(), 0..64),
        b in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        prop_assert_eq!(name_key(&a), name_key(&a));
        if a != b {
            prop_assert_ne!(name_key(&a), name_key(&b));
        }
    }

    #[test]
    fn singleflight_herd_coalesces_to_one_fetch(
        requester in any::<[u8; 32]>(),
        name in prop::collection::vec(any::<u8>(), 1..32),
        waiter_count in 0_usize..=16_usize,
        value in any::<u64>(),
        ttl_ms in 10_000_u64..=300_000_u64,
        t0 in 0_u64..=1_000_000_u64,
    ) {
        let mut front: ResolverFront<u64> = ResolverFront::new(requester, 64);
        let key = name_key(&name);

        prop_assert_eq!(front.lookup(&key, t0), Lookup::Fetch { serve: None });
        prop_assert_eq!(front.in_flight(), 1);

        let mut waiters = Vec::with_capacity(waiter_count);
        for _ in 0..waiter_count {
            match front.lookup(&key, t0) {
                Lookup::Wait { waiter, serve: None } => waiters.push(waiter),
                other => {
                    return Err(TestCaseError::fail(format!(
                        "expected Lookup::Wait with serve: None, got {other:?}"
                    )));
                }
            }
        }
        prop_assert_eq!(front.in_flight(), 1);

        let done = front.complete(&key, Fetched::Found { value, ttl_ms }, t0);
        prop_assert_eq!(done.answer.clone(), Answer::Found(value));
        prop_assert!(is_current(&done.answer));
        prop_assert_eq!(done.waiters, waiters);
        prop_assert_eq!(front.in_flight(), 0);
        prop_assert_eq!(front.bindings(), 1);

        // Immediately after completion, lookup is answered fresh from cache.
        prop_assert_eq!(front.lookup(&key, t0), Lookup::Fresh(value));
    }

    #[test]
    fn negative_cache_serves_absent_until_lease_expiry(
        requester in any::<[u8; 32]>(),
        name in prop::collection::vec(any::<u8>(), 1..32),
        ttl_secs in 1_u64..=30_u64,
        t0_secs in 0_u64..=10_000_u64,
    ) {
        let t0 = t0_secs * 1_000;
        let ttl_ms = ttl_secs * 1_000;
        let mut front: ResolverFront<u64> = ResolverFront::new(requester, 16);
        let key = name_key(&name);

        prop_assert_eq!(front.lookup(&key, t0), Lookup::Fetch { serve: None });
        let done = front.complete(&key, Fetched::NotFound { ttl_ms }, t0);
        prop_assert_eq!(&done.answer, &Answer::NotFound);
        prop_assert!(is_current(&done.answer));

        // Inside the negative lease: answered locally as Absent.
        prop_assert_eq!(front.lookup(&key, t0 + ttl_ms - 1), Lookup::Absent);
        // At exact expiry: triggers a fresh upstream fetch.
        prop_assert_eq!(front.lookup(&key, t0 + ttl_ms), Lookup::Fetch { serve: None });
    }

    #[test]
    fn unavailable_returns_unknown_when_cold_and_stale_after_expiry(
        requester in any::<[u8; 32]>(),
        name_a in prop::collection::vec(any::<u8>(), 1..24),
        name_b in prop::collection::vec(any::<u8>(), 1..24),
        value in any::<u64>(),
        ttl_ms in 5_000_u64..=60_000_u64,
        extra_ms in 1_u64..=10_000_u64,
    ) {
        let mut front: ResolverFront<u64> = ResolverFront::new(requester, 16);
        let key_cold = name_key(&name_a);
        prop_assert_eq!(front.lookup(&key_cold, 0), Lookup::Fetch { serve: None });
        let cold_done = front.complete(&key_cold, Fetched::Unavailable, 1);
        prop_assert_eq!(&cold_done.answer, &Answer::Unknown);
        prop_assert!(!is_current(&cold_done.answer));

        let key_warm = name_key(&name_b);
        let _ = front.lookup(&key_warm, 0);
        let _ = front.complete(&key_warm, Fetched::Found { value, ttl_ms }, 0);

        let after_expiry = ttl_ms + extra_ms;
        prop_assert_eq!(front.lookup(&key_warm, after_expiry), Lookup::Fetch { serve: None });
        let stale_done = front.complete(&key_warm, Fetched::Unavailable, after_expiry);
        prop_assert!(!is_current(&stale_done.answer));
        match stale_done.answer {
            Answer::Offline(offline) => {
                prop_assert_eq!(offline.value, value);
                prop_assert_eq!(offline.staleness, Staleness::Stale { age_ms: after_expiry });
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected Answer::Offline, got {other:?}"
                )));
            }
        }
    }

    #[test]
    fn max_bindings_capacity_is_enforced_with_floor_of_one(
        requester in any::<[u8; 32]>(),
        max_bindings in 0_usize..=6_usize,
        insert_count in 1_usize..=16_usize,
    ) {
        let mut front: ResolverFront<usize> = ResolverFront::new(requester, max_bindings);
        let expected_cap = max_bindings.max(1);
        for i in 0..insert_count {
            let key = name_key(&i.to_le_bytes());
            let now = (i as u64) * 10;
            let _ = front.lookup(&key, now);
            let _ = front.complete(
                &key,
                Fetched::Found {
                    value: i,
                    ttl_ms: 60_000,
                },
                now,
            );
            prop_assert!(front.bindings() <= expected_cap);
        }
        prop_assert_eq!(front.bindings(), insert_count.min(expected_cap));
    }
}

//! Property-based tests for `id_sync::namespace_front` (Run 152, Refs #22006).
//!
//! Covers BLAKE3 name keying determinism, singleflight herd coalescing and
//! waiter ordering, fresh/refresh-ahead/expiry transitions, offline staleness
//! badges and `is_current`, negative-cache miss lifecycles and overrides,
//! capacity-bounded oldest-first eviction, and saturation near `u64::MAX`.

use id_sync::namespace_front::{Answer, Fetched, Lookup, ResolverFront, is_current, name_key};
use id_sync::namespace_refresh::{OfflineAnswer, Staleness};
use proptest::prelude::*;

proptest! {
    #[test]
    fn prop_name_key_deterministic_and_distinct(
        a in proptest::collection::vec(any::<u8>(), 0..=128),
        b in proptest::collection::vec(any::<u8>(), 0..=128),
    ) {
        let ka = name_key(&a);
        prop_assert_eq!(ka, name_key(&a));
        if a != b {
            prop_assert_ne!(ka, name_key(&b));
        }
    }

    #[test]
    fn prop_singleflight_herd_coalesces_waiters_in_arrival_order(
        requester in any::<[u8; 32]>(),
        raw_name in proptest::collection::vec(any::<u8>(), 1..=64),
        waiter_count in 0_usize..=32,
        value in any::<u64>(),
        ttl_ms in 1_000_u64..=600_000,
        now in 0_u64..=10_000_000,
    ) {
        let mut front: ResolverFront<u64> = ResolverFront::new(requester, 16);
        let key = name_key(&raw_name);

        prop_assert_eq!(front.lookup(&key, now), Lookup::Fetch { serve: None });
        prop_assert_eq!(front.in_flight(), 1);

        let mut expected_waiters = Vec::with_capacity(waiter_count);
        for _ in 0..waiter_count {
            match front.lookup(&key, now) {
                Lookup::Wait { waiter, serve: None } => expected_waiters.push(waiter),
                other => {
                    return Err(TestCaseError::fail(format!(
                        "expected Lookup::Wait with serve=None, got {other:?}"
                    )));
                }
            }
        }
        for pair in expected_waiters.windows(2) {
            prop_assert!(pair[0] < pair[1]);
        }
        prop_assert_eq!(front.in_flight(), 1);

        let done = front.complete(&key, Fetched::Found { value, ttl_ms }, now);
        prop_assert_eq!(&done.answer, &Answer::Found(value));
        prop_assert!(is_current(&done.answer));
        prop_assert_eq!(done.waiters, expected_waiters);
        prop_assert_eq!(front.in_flight(), 0);
        prop_assert_eq!(front.bindings(), 1);
    }

    #[test]
    fn prop_fresh_refresh_ahead_and_expiry_lifecycle(
        requester in any::<[u8; 32]>(),
        raw_name in proptest::collection::vec(any::<u8>(), 1..=64),
        verified_at in 0_u64..=1_000_000_000,
        ttl_ms in 2_u64..=1_000_000,
        value in any::<u32>(),
    ) {
        let mut front: ResolverFront<u32> = ResolverFront::new(requester, 8);
        let key = name_key(&raw_name);

        prop_assert_eq!(front.lookup(&key, verified_at), Lookup::Fetch { serve: None });
        let _ = front.complete(&key, Fetched::Found { value, ttl_ms }, verified_at);

        let Some(due) = front.refresh_due(&key) else {
            return Err(TestCaseError::fail("refresh_due must be Some after Found"));
        };
        let expires_at = verified_at + ttl_ms;
        prop_assert!(due >= verified_at);
        prop_assert!(due < expires_at);

        if due > verified_at {
            prop_assert_eq!(front.lookup(&key, verified_at), Lookup::Fresh(value));
            prop_assert_eq!(front.lookup(&key, due - 1), Lookup::Fresh(value));
        }

        // At due, leader refreshes ahead while still serving the current value.
        prop_assert_eq!(front.lookup(&key, due), Lookup::Fetch { serve: Some(value) });
        let second = front.lookup(&key, due);
        prop_assert!(matches!(second, Lookup::Wait { serve: Some(v), .. } if v == value), "expected Lookup::Wait");

        // Landing Unavailable inside the lease serves Offline(WithinLease).
        let during_lease = front.complete(&key, Fetched::Unavailable, due);
        prop_assert_eq!(
            &during_lease.answer,
            &Answer::Offline(OfflineAnswer {
                value,
                staleness: Staleness::WithinLease {
                    age_ms: due - verified_at,
                },
            })
        );
        prop_assert!(is_current(&during_lease.answer));
        prop_assert_eq!(during_lease.waiters.len(), 1);

        // At expiry, lookup fetches with no serveable value and Unavailable is Stale.
        prop_assert_eq!(front.lookup(&key, expires_at), Lookup::Fetch { serve: None });
        let after_expiry = front.complete(&key, Fetched::Unavailable, expires_at);
        prop_assert_eq!(
            &after_expiry.answer,
            &Answer::Offline(OfflineAnswer {
                value,
                staleness: Staleness::Stale { age_ms: ttl_ms },
            })
        );
        prop_assert!(!is_current(&after_expiry.answer));
    }

    #[test]
    fn prop_unknown_when_unavailable_without_prior_binding(
        requester in any::<[u8; 32]>(),
        raw_name in proptest::collection::vec(any::<u8>(), 1..=64),
        now in any::<u64>(),
    ) {
        let mut front: ResolverFront<u32> = ResolverFront::new(requester, 4);
        let key = name_key(&raw_name);
        prop_assert_eq!(front.lookup(&key, now), Lookup::Fetch { serve: None });
        let done = front.complete(&key, Fetched::Unavailable, now);
        prop_assert_eq!(&done.answer, &Answer::Unknown);
        prop_assert!(!is_current(&done.answer));
    }

    #[test]
    fn prop_negative_cache_miss_lifecycle_and_override(
        requester in any::<[u8; 32]>(),
        raw_name in proptest::collection::vec(any::<u8>(), 1..=64),
        base_sec in 0_u64..=1_000_000,
        ttl_secs in 1_u64..=60,
        value in any::<u32>(),
    ) {
        let mut front: ResolverFront<u32> = ResolverFront::new(requester, 8);
        let key = name_key(&raw_name);
        let base_ms = base_sec * 1_000;
        let ttl_ms = ttl_secs * 1_000;

        // First populate a binding, then overwrite it with NotFound.
        let _ = front.complete(&key, Fetched::Found { value, ttl_ms: 60_000 }, base_ms);
        prop_assert_eq!(front.bindings(), 1);

        let miss = front.complete(&key, Fetched::NotFound { ttl_ms }, base_ms);
        prop_assert_eq!(&miss.answer, &Answer::NotFound);
        prop_assert!(is_current(&miss.answer));
        prop_assert_eq!(front.bindings(), 0);
        prop_assert!(front.refresh_due(&key).is_none());

        // Inside the negative lease: Lookup::Absent.
        prop_assert_eq!(front.lookup(&key, base_ms), Lookup::Absent);
        prop_assert_eq!(front.lookup(&key, base_ms + ttl_ms - 1), Lookup::Absent);
        // Once expired: Lookup::Fetch.
        prop_assert_eq!(
            front.lookup(&key, base_ms + ttl_ms),
            Lookup::Fetch { serve: None }
        );

        // A later Found replaces a fresh negative entry immediately.
        let _ = front.complete(&key, Fetched::NotFound { ttl_ms }, base_ms + ttl_ms);
        prop_assert_eq!(front.lookup(&key, base_ms + ttl_ms), Lookup::Absent);
        let _ = front.complete(
            &key,
            Fetched::Found {
                value: value.wrapping_add(1),
                ttl_ms: 60_000,
            },
            base_ms + ttl_ms,
        );
        prop_assert_eq!(
            front.lookup(&key, base_ms + ttl_ms),
            Lookup::Fresh(value.wrapping_add(1))
        );
    }

    #[test]
    fn prop_capacity_bound_and_oldest_first_eviction(
        requester in any::<[u8; 32]>(),
        cap in 0_usize..=8,
        insert_count in 1_usize..=20,
    ) {
        let effective_cap = cap.max(1);
        let mut front: ResolverFront<usize> = ResolverFront::new(requester, cap);
        let keys: Vec<[u8; 32]> = (0..insert_count)
            .map(|i| name_key(format!("host-{i}.example").as_bytes()))
            .collect();

        for (i, key) in keys.iter().enumerate() {
            let t = (i as u64) * 10;
            let _ = front.complete(
                key,
                Fetched::Found {
                    value: i,
                    ttl_ms: 100_000,
                },
                t,
            );
            prop_assert!(front.bindings() <= effective_cap);
        }

        let expected_len = insert_count.min(effective_cap);
        prop_assert_eq!(front.bindings(), expected_len);
        let evicted = insert_count.saturating_sub(effective_cap);
        for (i, key) in keys.iter().enumerate() {
            if i < evicted {
                prop_assert!(front.refresh_due(key).is_none());
            } else {
                prop_assert!(front.refresh_due(key).is_some());
            }
        }
    }

    #[test]
    fn prop_near_u64_max_timestamps_never_panic(
        requester in any::<[u8; 32]>(),
        raw_name in proptest::collection::vec(any::<u8>(), 1..=32),
        offset_from_max in 0_u64..=5_000,
        ttl_ms in 0_u64..=10_000,
    ) {
        let now = u64::MAX - offset_from_max;
        let mut front: ResolverFront<u8> = ResolverFront::new(requester, 4);
        let key = name_key(&raw_name);
        let _ = front.lookup(&key, now);
        let _ = front.complete(&key, Fetched::Found { value: 7, ttl_ms }, now);
        let _ = front.refresh_due(&key);
        let _ = front.lookup(&key, u64::MAX);
        let _ = front.complete(&key, Fetched::Unavailable, u64::MAX);
        let _ = front.complete(&key, Fetched::NotFound { ttl_ms }, u64::MAX);
        let _ = front.lookup(&key, u64::MAX);
    }
}

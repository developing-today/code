#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `id_sync::namespace_front` (Run 150).
//!
//! Covers BLAKE3 `name_key` determinism, singleflight herd coalescing and
//! waiter ordering, jittered refresh-ahead with `WithinLease`/`Stale` offline
//! badges, negative-cache lease boundaries and replacement transitions, and
//! oldest-first capacity eviction.

use id_sync::namespace_front::{Answer, Fetched, Lookup, ResolverFront, is_current, name_key};
use id_sync::namespace_refresh::Staleness;
use proptest::prelude::*;

proptest! {
    #[test]
    fn name_key_is_deterministic_and_distinct_for_distinct_names(
        a in prop::collection::vec(any::<u8>(), 0..=64),
        b in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        prop_assert_eq!(name_key(&a), name_key(&a));
        if a != b {
            prop_assert_ne!(name_key(&a), name_key(&b));
        }
    }

    #[test]
    fn singleflight_coalesces_herd_and_preserves_waiter_order(
        hub in any::<[u8; 32]>(),
        raw_name in prop::collection::vec(any::<u8>(), 1..=48),
        value in any::<u64>(),
        waiter_count in 0usize..=24usize,
        t0 in 0u64..=1_000_000u64,
        ttl_ms in 10_000u64..=120_000u64,
    ) {
        let mut front: ResolverFront<u64> = ResolverFront::new(hub, 64);
        let key = name_key(&raw_name);

        prop_assert_eq!(front.lookup(&key, t0), Lookup::Fetch { serve: None });
        prop_assert_eq!(front.in_flight(), 1);

        let mut expected_waiters = Vec::with_capacity(waiter_count);
        for step in 0..waiter_count {
            let now = t0.saturating_add(u64::try_from(step).unwrap());
            match front.lookup(&key, now) {
                Lookup::Wait { waiter, serve } => {
                    prop_assert_eq!(serve, None);
                    expected_waiters.push(waiter);
                }
                other => prop_assert!(false, "expected Lookup::Wait, got {other:?}"),
            }
        }
        prop_assert_eq!(front.in_flight(), 1);

        let done = front.complete(&key, Fetched::Found { value, ttl_ms }, t0);
        prop_assert_eq!(&done.answer, &Answer::Found(value));
        prop_assert!(is_current(&done.answer));
        prop_assert_eq!(done.waiters, expected_waiters);
        prop_assert_eq!(front.in_flight(), 0);
        prop_assert_eq!(front.bindings(), 1);
    }

    #[test]
    fn refresh_ahead_and_offline_staleness_badges_follow_lease_bounds(
        hub in any::<[u8; 32]>(),
        raw_name in prop::collection::vec(any::<u8>(), 1..=32),
        value in any::<u32>(),
        t0 in 1_000u64..=1_000_000u64,
        ttl_ms in 2_000u64..=120_000u64,
        extra_stale in 1u64..=10_000u64,
    ) {
        let mut front: ResolverFront<u32> = ResolverFront::new(hub, 16);
        let key = name_key(&raw_name);

        let _ = front.lookup(&key, t0);
        let _ = front.complete(&key, Fetched::Found { value, ttl_ms }, t0);

        let due = front.refresh_due(&key).unwrap();
        let expiry = t0.saturating_add(ttl_ms);
        prop_assert!(due >= t0 && due <= expiry);

        if due > t0 {
            prop_assert_eq!(front.lookup(&key, due - 1), Lookup::Fresh(value));
        }

        if due < expiry {
            prop_assert_eq!(front.lookup(&key, due), Lookup::Fetch { serve: Some(value) });
            prop_assert!(matches!(
                front.lookup(&key, due),
                Lookup::Wait { serve: Some(v), .. } if v == value
            ), "expected due");
            let within = front.complete(&key, Fetched::Unavailable, due);
            prop_assert!(is_current(&within.answer));
            prop_assert!(matches!(
                within.answer,
                Answer::Offline(ref off)
                    if off.value == value && matches!(off.staleness, Staleness::WithinLease { .. })
            ), "expected Answer::Offline");
        }

        // After expiry, serve is None and Unavailable yields a Stale offline answer.
        prop_assert_eq!(front.lookup(&key, expiry), Lookup::Fetch { serve: None });
        let stale_at = expiry.saturating_add(extra_stale);
        let stale = front.complete(&key, Fetched::Unavailable, stale_at);
        prop_assert!(!is_current(&stale.answer));
        prop_assert!(matches!(
            stale.answer,
            Answer::Offline(ref off)
                if off.value == value && matches!(off.staleness, Staleness::Stale { .. })
        ), "expected Answer::Offline");
    }

    #[test]
    fn negative_cache_answers_absent_within_lease_and_transitions_cleanly(
        hub in any::<[u8; 32]>(),
        raw_name in prop::collection::vec(any::<u8>(), 1..=32),
        t0_secs in 1u64..=100_000u64,
        ttl_secs in 1u64..=60u64,
        offset_ms in 0u64..=59_999u64,
        value in any::<u32>(),
    ) {
        let mut front: ResolverFront<u32> = ResolverFront::new(hub, 16);
        let key = name_key(&raw_name);
        let t0 = t0_secs * 1_000;
        let ttl_ms = ttl_secs * 1_000;

        let _ = front.lookup(&key, t0);
        let miss = front.complete(&key, Fetched::NotFound { ttl_ms }, t0);
        prop_assert_eq!(&miss.answer, &Answer::NotFound);
        prop_assert!(is_current(&miss.answer));

        let within_offset = offset_ms % ttl_ms;
        prop_assert_eq!(front.lookup(&key, t0 + within_offset), Lookup::Absent);
        prop_assert_eq!(
            front.lookup(&key, t0 + ttl_ms),
            Lookup::Fetch { serve: None }
        );

        // Landing Found clears negative entry and installs binding.
        let found = front.complete(
            &key,
            Fetched::Found {
                value,
                ttl_ms: 60_000,
            },
            t0 + ttl_ms,
        );
        prop_assert_eq!(found.answer, Answer::Found(value));
        prop_assert_eq!(front.bindings(), 1);
        prop_assert_eq!(front.lookup(&key, t0 + ttl_ms), Lookup::Fresh(value));

        // Landing NotFound forgets binding and caches absence again.
        let miss2 = front.complete(&key, Fetched::NotFound { ttl_ms: 10_000 }, t0 + ttl_ms + 1_000);
        prop_assert_eq!(miss2.answer, Answer::NotFound);
        prop_assert_eq!(front.bindings(), 0);
        prop_assert_eq!(front.lookup(&key, t0 + ttl_ms + 2_000), Lookup::Absent);
    }

    #[test]
    fn capacity_bound_clamps_zero_to_one_and_evicts_oldest_first(
        hub in any::<[u8; 32]>(),
        max_bindings in 0usize..=8usize,
        insert_count in 1usize..=16usize,
    ) {
        let mut front: ResolverFront<usize> = ResolverFront::new(hub, max_bindings);
        let cap = max_bindings.max(1);
        let keys: Vec<[u8; 32]> = (0..insert_count)
            .map(|i| name_key(format!("cap-key-{i}").as_bytes()))
            .collect();

        for (idx, key) in keys.iter().enumerate() {
            let ts = u64::try_from(idx + 1).unwrap() * 10;
            let _ = front.lookup(key, ts);
            let _ = front.complete(
                key,
                Fetched::Found {
                    value: idx,
                    ttl_ms: 60_000,
                },
                ts,
            );
            prop_assert!(front.bindings() <= cap);
        }

        let expected_len = insert_count.min(cap);
        prop_assert_eq!(front.bindings(), expected_len);

        let evicted = insert_count.saturating_sub(cap);
        for key in &keys[..evicted] {
            prop_assert!(front.refresh_due(key).is_none());
        }
        for key in &keys[evicted..] {
            prop_assert!(front.refresh_due(key).is_some());
        }
    }

    #[test]
    fn unavailable_on_never_verified_key_is_unknown_and_not_current(
        hub in any::<[u8; 32]>(),
        raw_name in prop::collection::vec(any::<u8>(), 0..=32),
        now in any::<u64>(),
    ) {
        let mut front: ResolverFront<u32> = ResolverFront::new(hub, 8);
        let key = name_key(&raw_name);
        let _ = front.lookup(&key, now);
        let done = front.complete(&key, Fetched::Unavailable, now);
        prop_assert_eq!(&done.answer, &Answer::Unknown);
        prop_assert!(!is_current(&done.answer));
        prop_assert_eq!(front.bindings(), 0);
        prop_assert_eq!(front.in_flight(), 0);
    }
}

#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based audit tests for [`id_sync::namespace_front`] (Run 119).
//!
//! Covers `name_key` determinism and injectivity; singleflight herd collapse and
//! arrival-order waiter delivery; jittered refresh-ahead serving and offline
//! `Staleness::WithinLease` vs. `Staleness::Stale` classification via
//! `is_current`; negative-cache replacement and TTL expiry; and `max_bindings`
//! oldest-out eviction bounds.
//!
//! Refs #22006.

use id_sync::namespace_front::{Answer, Fetched, Lookup, ResolverFront, is_current, name_key};
use id_sync::namespace_refresh::Staleness;
use proptest::prelude::*;

proptest! {
    #[test]
    fn name_key_is_deterministic_and_injective(
        a in prop::collection::vec(any::<u8>(), 0..64),
        b in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let ka = name_key(&a);
        let kb = name_key(&b);
        prop_assert_eq!(ka, name_key(&a));
        prop_assert_eq!(ka == kb, a == b);
    }

    #[test]
    fn singleflight_herd_collapses_to_one_fetch_and_preserves_waiter_order(
        hub in any::<[u8; 32]>(),
        name in "[a-z0-9.-]{1,24}",
        waiter_count in 0usize..32,
        val in any::<u64>(),
        ttl_ms in 1_000u64..120_000,
    ) {
        let mut front = ResolverFront::new(hub, 16);
        let key = name_key(name.as_bytes());

        prop_assert_eq!(front.lookup(&key, 0), Lookup::Fetch { serve: None });
        prop_assert_eq!(front.in_flight(), 1);

        let mut expected_waiters = Vec::with_capacity(waiter_count);
        for i in 0..waiter_count {
            match front.lookup(&key, (i as u64) + 1) {
                Lookup::Wait { waiter, serve } => {
                    prop_assert_eq!(serve, None);
                    expected_waiters.push(waiter);
                }
                other => {
                    return Err(TestCaseError::fail(format!("expected Wait, got {other:?}")));
                }
            }
        }
        prop_assert_eq!(front.in_flight(), 1);

        let done = front.complete(
            &key,
            Fetched::Found { value: val, ttl_ms },
            (waiter_count as u64) + 2,
        );
        prop_assert_eq!(done.answer.clone(), Answer::Found(val));
        prop_assert!(is_current(&done.answer));
        prop_assert_eq!(done.waiters, expected_waiters);
        prop_assert_eq!(front.in_flight(), 0);
        prop_assert_eq!(front.bindings(), 1);
    }

    #[test]
    fn refresh_ahead_and_offline_staleness_badge_invariants(
        hub in any::<[u8; 32]>(),
        name in "[a-z0-9]{1,20}",
        t0 in 0u64..100_000,
        ttl_ms in 10_000u64..300_000,
        extra_stale in 1u64..60_000,
        val in any::<u32>(),
    ) {
        let mut front = ResolverFront::new(hub, 8);
        let key = name_key(name.as_bytes());

        // Unknown key with Unavailable returns Answer::Unknown (not current).
        prop_assert_eq!(front.lookup(&key, t0), Lookup::Fetch { serve: None });
        let unknown = front.complete(&key, Fetched::Unavailable, t0);
        prop_assert_eq!(unknown.answer.clone(), Answer::Unknown);
        prop_assert!(!is_current(&unknown.answer));

        // Populate verified binding at t0.
        prop_assert_eq!(front.lookup(&key, t0), Lookup::Fetch { serve: None });
        front.complete(&key, Fetched::Found { value: val, ttl_ms }, t0);

        let due = front.refresh_due(&key).unwrap();
        prop_assert!(due >= t0 && due <= t0 + ttl_ms);

        // Strictly before refresh_due, lookup is Fresh.
        if due > t0 {
            prop_assert_eq!(front.lookup(&key, due - 1), Lookup::Fresh(val));
        }

        // At refresh_due (still within lease), leader fetches while serving cached value.
        if due < t0 + ttl_ms {
            prop_assert_eq!(front.lookup(&key, due), Lookup::Fetch { serve: Some(val) });
            prop_assert!(matches!(
                front.lookup(&key, due),
                Lookup::Wait { serve: Some(v), .. } if v == val
            ), "expected Lookup::Wait serving the cached value");

            // Outage while still within lease yields Offline(WithinLease), which is_current.
            let within = front.complete(&key, Fetched::Unavailable, due);
            prop_assert!(is_current(&within.answer));
            prop_assert!(matches!(
                within.answer,
                Answer::Offline(ref o)
                    if o.value == val && matches!(o.staleness, Staleness::WithinLease { .. })
            ), "expected Offline answer with WithinLease staleness");
        }

        // At or after t0 + ttl_ms, serve is None and Unavailable yields Stale (not current).
        let after_expiry = t0 + ttl_ms + extra_stale;
        prop_assert_eq!(front.lookup(&key, after_expiry), Lookup::Fetch { serve: None });
        let stale = front.complete(&key, Fetched::Unavailable, after_expiry);
        prop_assert!(!is_current(&stale.answer));
        prop_assert!(matches!(
            stale.answer,
            Answer::Offline(ref o)
                if o.value == val && matches!(o.staleness, Staleness::Stale { .. })
        ), "expected Offline answer with Stale staleness");
    }

    #[test]
    fn max_bindings_cap_and_negative_cache_replacement_invariants(
        hub in any::<[u8; 32]>(),
        raw_cap in 0usize..=6,
        total_keys in 1usize..=12,
        neg_ttl_secs in 1u64..=30,
    ) {
        let effective_cap = raw_cap.max(1);
        let mut front = ResolverFront::new(hub, raw_cap);
        let keys: Vec<[u8; 32]> = (0..total_keys)
            .map(|i| name_key(format!("node-{i}").as_bytes()))
            .collect();

        for (i, key) in keys.iter().enumerate() {
            let now = (i as u64) * 10;
            front.lookup(key, now);
            front.complete(
                key,
                Fetched::Found {
                    value: i as u32,
                    ttl_ms: 600_000,
                },
                now,
            );
            prop_assert!(front.bindings() <= effective_cap);
        }

        prop_assert_eq!(front.bindings(), total_keys.min(effective_cap));
        let evicted_count = total_keys.saturating_sub(effective_cap);
        for k in &keys[..evicted_count] {
            prop_assert!(front.refresh_due(k).is_none());
        }
        for k in &keys[evicted_count..] {
            prop_assert!(front.refresh_due(k).is_some());
        }

        // Completing NotFound on the newest key removes its verified binding and serves Absent
        // until the negative lease expires.
        let newest = keys[total_keys - 1];
        let t_miss = 100_000;
        let done = front.complete(
            &newest,
            Fetched::NotFound {
                ttl_ms: neg_ttl_secs * 1_000,
            },
            t_miss,
        );
        prop_assert_eq!(done.answer.clone(), Answer::NotFound);
        prop_assert!(is_current(&done.answer));
        prop_assert!(front.refresh_due(&newest).is_none());
        prop_assert_eq!(front.lookup(&newest, t_miss), Lookup::Absent);
        prop_assert_eq!(
            front.lookup(&newest, t_miss + neg_ttl_secs * 1_000 - 1),
            Lookup::Absent
        );
        prop_assert_eq!(
            front.lookup(&newest, t_miss + neg_ttl_secs * 1_000),
            Lookup::Fetch { serve: None }
        );
    }
}

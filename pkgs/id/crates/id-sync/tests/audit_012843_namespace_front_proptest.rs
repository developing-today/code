//! Property-based tests for `id_sync::namespace_front` (Run 189, seed `cd1683a633eb7023`).
//!
//! Refs #22006.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::namespace_front::{Answer, Fetched, Lookup, ResolverFront, is_current, name_key};
use id_sync::namespace_refresh::Staleness;
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_name_key_deterministic_and_distinct_for_distinct_names(
        a in proptest::collection::vec(any::<u8>(), 0..64),
        b in proptest::collection::vec(any::<u8>(), 0..64),
    ) {
        let ka1 = name_key(&a);
        let ka2 = name_key(&a);
        prop_assert_eq!(ka1, ka2);
        if a != b {
            prop_assert_ne!(ka1, name_key(&b));
        }
    }

    #[test]
    fn prop_singleflight_burst_has_one_leader_and_ordered_waiters(
        requester in any::<[u8; 32]>(),
        name in proptest::collection::vec(any::<u8>(), 1..32),
        burst in 2usize..=12,
        now in 0u64..=1_000_000_000,
        value in any::<u64>(),
        ttl_ms in 1_000u64..=300_000,
    ) {
        let mut front: ResolverFront<u64> = ResolverFront::new(requester, 16);
        let key = name_key(&name);

        let first = front.lookup(&key, now);
        prop_assert_eq!(first, Lookup::Fetch { serve: None });
        prop_assert_eq!(front.in_flight(), 1);

        let mut expected_waiters = Vec::with_capacity(burst - 1);
        for _ in 1..burst {
            match front.lookup(&key, now) {
                Lookup::Wait { waiter, serve } => {
                    prop_assert_eq!(serve, None);
                    expected_waiters.push(waiter);
                }
                other => prop_assert!(false, "expected Lookup::Wait, got {other:?}"),
            }
            prop_assert_eq!(front.in_flight(), 1);
        }

        let completion = front.complete(&key, Fetched::Found { value, ttl_ms }, now);
        prop_assert_eq!(&completion.answer, &Answer::Found(value));
        prop_assert_eq!(completion.waiters, expected_waiters);
        prop_assert!(is_current(&completion.answer));
        prop_assert_eq!(front.in_flight(), 0);
        prop_assert_eq!(front.bindings(), 1);
    }

    #[test]
    fn prop_fresh_then_refresh_ahead_then_expired_lifecycle(
        requester in any::<[u8; 32]>(),
        name in proptest::collection::vec(any::<u8>(), 1..32),
        now in 0u64..=1_000_000_000,
        ttl_ms in 10_000u64..=1_000_000,
        value in any::<u64>(),
    ) {
        let mut front: ResolverFront<u64> = ResolverFront::new(requester, 8);
        let key = name_key(&name);

        prop_assert_eq!(front.lookup(&key, now), Lookup::Fetch { serve: None });
        let _ = front.complete(&key, Fetched::Found { value, ttl_ms }, now);

        let expiry = now.saturating_add(ttl_ms);
        let refresh_at = front.refresh_due(&key).unwrap();
        prop_assert!(refresh_at >= now);
        prop_assert!(refresh_at <= expiry);

        if refresh_at > now {
            prop_assert_eq!(front.lookup(&key, refresh_at - 1), Lookup::Fresh(value));
            prop_assert_eq!(front.in_flight(), 0);
        }

        if refresh_at < expiry {
            prop_assert_eq!(
                front.lookup(&key, refresh_at),
                Lookup::Fetch { serve: Some(value) }
            );
            match front.lookup(&key, refresh_at) {
                Lookup::Wait { serve, .. } => prop_assert_eq!(serve, Some(value)),
                other => prop_assert!(false, "expected Wait with stale serve, got {other:?}"),
            }
            let offline_within = front.complete(&key, Fetched::Unavailable, refresh_at);
            match &offline_within.answer {
                Answer::Offline(off) => {
                    prop_assert_eq!(off.value, value);
                    prop_assert!(matches!(off.staleness, Staleness::WithinLease { .. }), "expected the asserted variant");
                }
                other => prop_assert!(false, "expected Answer::Offline, got {other:?}"),
            }
            prop_assert!(is_current(&offline_within.answer));
        }

        prop_assert_eq!(front.lookup(&key, expiry), Lookup::Fetch { serve: None });
        let offline_expired = front.complete(&key, Fetched::Unavailable, expiry);
        match &offline_expired.answer {
            Answer::Offline(off) => {
                prop_assert_eq!(off.value, value);
                prop_assert!(matches!(off.staleness, Staleness::Stale { .. }), "expected the asserted variant");
            }
            other => prop_assert!(false, "expected Answer::Offline expired, got {other:?}"),
        }
        prop_assert!(!is_current(&offline_expired.answer));
    }

    #[test]
    fn prop_max_bindings_cap_and_oldest_verified_eviction(
        requester in any::<[u8; 32]>(),
        max_bindings in 0usize..=6,
        count in 1usize..=16,
    ) {
        let cap = max_bindings.max(1);
        let mut front: ResolverFront<usize> = ResolverFront::new(requester, max_bindings);
        let keys: Vec<[u8; 32]> = (0..count)
            .map(|i| name_key(&i.to_le_bytes()))
            .collect();

        for (i, key) in keys.iter().enumerate() {
            let t = 1_000u64 * (i as u64 + 1);
            let _ = front.lookup(key, t);
            let _ = front.complete(
                key,
                Fetched::Found {
                    value: i,
                    ttl_ms: 60_000,
                },
                t,
            );
            prop_assert!(front.bindings() <= cap);
        }

        prop_assert_eq!(front.bindings(), count.min(cap));
        let evicted = count.saturating_sub(cap);
        for (i, key) in keys.iter().enumerate() {
            if i < evicted {
                prop_assert_eq!(front.refresh_due(key), None);
            } else {
                prop_assert!(front.refresh_due(key).is_some());
            }
        }
    }

    #[test]
    fn prop_negative_cache_suppresses_refetch_and_found_clears_it(
        requester in any::<[u8; 32]>(),
        name in proptest::collection::vec(any::<u8>(), 1..32),
        now in 0u64..=1_000_000_000,
        neg_ttl_ms in 2_000u64..=60_000,
        value in any::<u64>(),
    ) {
        let mut front: ResolverFront<u64> = ResolverFront::new(requester, 8);
        let key = name_key(&name);

        prop_assert_eq!(front.lookup(&key, now), Lookup::Fetch { serve: None });
        let neg = front.complete(&key, Fetched::NotFound { ttl_ms: neg_ttl_ms }, now);
        prop_assert_eq!(&neg.answer, &Answer::NotFound);
        prop_assert!(is_current(&neg.answer));
        prop_assert_eq!(front.refresh_due(&key), None);

        prop_assert_eq!(front.lookup(&key, now), Lookup::Absent);
        prop_assert_eq!(front.in_flight(), 0);

        let after_neg = now.saturating_add(neg_ttl_ms).saturating_add(2_000);
        prop_assert_eq!(front.lookup(&key, after_neg), Lookup::Fetch { serve: None });
        let found = front.complete(
            &key,
            Fetched::Found {
                value,
                ttl_ms: 60_000,
            },
            after_neg,
        );
        prop_assert_eq!(found.answer, Answer::Found(value));
        let due = front.refresh_due(&key).unwrap();
        if due > after_neg {
            prop_assert_eq!(front.lookup(&key, after_neg), Lookup::Fresh(value));
        }
    }

    #[test]
    fn prop_unavailable_without_prior_binding_is_unknown_and_not_current(
        requester in any::<[u8; 32]>(),
        name in proptest::collection::vec(any::<u8>(), 1..32),
        now in 0u64..=1_000_000_000,
    ) {
        let mut front: ResolverFront<u64> = ResolverFront::new(requester, 4);
        let key = name_key(&name);

        prop_assert_eq!(front.lookup(&key, now), Lookup::Fetch { serve: None });
        let done = front.complete(&key, Fetched::Unavailable, now);
        prop_assert_eq!(&done.answer, &Answer::Unknown);
        prop_assert!(!is_current(&done.answer));
        prop_assert_eq!(front.bindings(), 0);
        prop_assert_eq!(front.in_flight(), 0);
    }

    #[test]
    fn prop_reholding_same_key_does_not_inflate_binding_count(
        requester in any::<[u8; 32]>(),
        name in proptest::collection::vec(any::<u8>(), 1..32),
        values in proptest::collection::vec(any::<u64>(), 2..=8),
    ) {
        let mut front: ResolverFront<u64> = ResolverFront::new(requester, 4);
        let key = name_key(&name);

        for (idx, &v) in values.iter().enumerate() {
            let t = 1_000u64 * (idx as u64 + 1);
            let _ = front.complete(&key, Fetched::Found { value: v, ttl_ms: 60_000 }, t);
            prop_assert_eq!(front.bindings(), 1);
        }

        let last_t = 1_000u64 * (values.len() as u64);
        let last_v = *values.last().unwrap();
        let due = front.refresh_due(&key).unwrap();
        if due > last_t {
            prop_assert_eq!(front.lookup(&key, last_t), Lookup::Fresh(last_v));
        }
    }

    #[test]
    fn prop_zero_ttl_never_serves_fresh(
        requester in any::<[u8; 32]>(),
        name in proptest::collection::vec(any::<u8>(), 1..32),
        now in 0u64..=1_000_000_000,
        delta in 0u64..=10_000,
        value in any::<u64>(),
    ) {
        let mut front: ResolverFront<u64> = ResolverFront::new(requester, 4);
        let key = name_key(&name);

        let _ = front.lookup(&key, now);
        let _ = front.complete(&key, Fetched::Found { value, ttl_ms: 0 }, now);

        let query_t = now.saturating_add(delta);
        prop_assert_eq!(front.lookup(&key, query_t), Lookup::Fetch { serve: None });
    }
}

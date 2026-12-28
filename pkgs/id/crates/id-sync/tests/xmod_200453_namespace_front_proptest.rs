//! Property-based tests for `id_sync::namespace_front` (Refs #22006).
//!
//! Covers `name_key`, `ResolverFront` singleflight coalescing, refresh-ahead,
//! negative caching, offline fallback staleness badges, `is_current`, and
//! bounded oldest-first eviction.

use id_sync::namespace_front::{
    Answer, Fetched, Lookup, ResolverFront, is_current, name_key,
};
use id_sync::namespace_refresh::{OfflineAnswer, Staleness};
use proptest::prelude::*;

proptest! {
    #[test]
    fn name_key_is_deterministic_and_separates_distinct_inputs(
        a in prop::collection::vec(any::<u8>(), 0..96),
        b in prop::collection::vec(any::<u8>(), 0..96),
    ) {
        prop_assert_eq!(name_key(&a), name_key(&a));
        if a != b {
            prop_assert_ne!(name_key(&a), name_key(&b));
        }
    }

    #[test]
    fn cold_herd_coalesces_to_single_fetch_and_delivers_waiters_in_arrival_order(
        requester in any::<[u8; 32]>(),
        name in prop::collection::vec(any::<u8>(), 0..64),
        extra_waiters in 1usize..16,
        now in 0u64..1_000_000_000,
        value in any::<u64>(),
        ttl_ms in 1_000u64..600_000,
    ) {
        let key = name_key(&name);
        let mut front: ResolverFront<u64> = ResolverFront::new(requester, 16);

        let leader = front.lookup(&key, now);
        prop_assert_eq!(leader, Lookup::Fetch { serve: None });
        prop_assert_eq!(front.in_flight(), 1);

        let mut expected_waiters = Vec::with_capacity(extra_waiters);
        for _ in 0..extra_waiters {
            match front.lookup(&key, now) {
                Lookup::Wait { waiter, serve } => {
                    prop_assert_eq!(serve, None);
                    if let Some(&prev) = expected_waiters.last() {
                        prop_assert!(waiter > prev);
                    }
                    expected_waiters.push(waiter);
                }
                other => {
                    return Err(TestCaseError::fail(format!(
                        "expected Lookup::Wait during in-flight fetch, got {other:?}"
                    )));
                }
            }
            prop_assert_eq!(front.in_flight(), 1);
        }

        let done = front.complete(&key, Fetched::Found { value, ttl_ms }, now);
        prop_assert_eq!(&done.answer, &Answer::Found(value));
        prop_assert_eq!(done.waiters, expected_waiters);
        prop_assert!(is_current(&done.answer));
        prop_assert_eq!(front.in_flight(), 0);
        prop_assert_eq!(front.bindings(), 1);
    }

    #[test]
    fn refresh_ahead_serves_cached_binding_until_expiry_and_fresh_before_due(
        requester in any::<[u8; 32]>(),
        name in prop::collection::vec(any::<u8>(), 0..64),
        t0 in 0u64..1_000_000_000,
        ttl_ms in 10u64..600_000,
        v1 in any::<u64>(),
        v2 in any::<u64>(),
        waiter_count in 1usize..8,
    ) {
        let key = name_key(&name);
        let mut front: ResolverFront<u64> = ResolverFront::new(requester, 8);

        let _ = front.lookup(&key, t0);
        let _ = front.complete(&key, Fetched::Found { value: v1, ttl_ms }, t0);

        let Some(due) = front.refresh_due(&key) else {
            return Err(TestCaseError::fail("expected refresh_due after Found"));
        };
        prop_assert!(due > t0);
        prop_assert!(due < t0.saturating_add(ttl_ms));

        prop_assert_eq!(front.lookup(&key, t0), Lookup::Fresh(v1));
        prop_assert_eq!(front.lookup(&key, due - 1), Lookup::Fresh(v1));
        prop_assert_eq!(front.in_flight(), 0);

        prop_assert_eq!(front.lookup(&key, due), Lookup::Fetch { serve: Some(v1) });
        let mut expected_waiters = Vec::with_capacity(waiter_count);
        for _ in 0..waiter_count {
            match front.lookup(&key, due) {
                Lookup::Wait { waiter, serve } => {
                    prop_assert_eq!(serve, Some(v1));
                    expected_waiters.push(waiter);
                }
                other => {
                    return Err(TestCaseError::fail(format!(
                        "expected Lookup::Wait with serve=Some(v1), got {other:?}"
                    )));
                }
            }
        }

        let done = front.complete(&key, Fetched::Found { value: v2, ttl_ms }, due);
        prop_assert_eq!(done.answer, Answer::Found(v2));
        prop_assert_eq!(done.waiters, expected_waiters);
        prop_assert_eq!(front.in_flight(), 0);
        prop_assert_eq!(front.lookup(&key, due), Lookup::Fresh(v2));
    }

    #[test]
    fn negative_cache_returns_absent_until_second_granularity_expiry_and_clears_on_found(
        requester in any::<[u8; 32]>(),
        name in prop::collection::vec(any::<u8>(), 0..64),
        t0_sec in 0u64..1_000_000,
        ttl_secs in 1u64..300,
        value in any::<u64>(),
    ) {
        let t0 = t0_sec * 1_000;
        let ttl_ms = ttl_secs * 1_000;
        let key = name_key(&name);
        let mut front: ResolverFront<u64> = ResolverFront::new(requester, 8);

        prop_assert_eq!(front.lookup(&key, t0), Lookup::Fetch { serve: None });
        let done = front.complete(&key, Fetched::NotFound { ttl_ms }, t0);
        prop_assert_eq!(&done.answer, &Answer::NotFound);
        prop_assert!(is_current(&done.answer));
        prop_assert_eq!(front.bindings(), 0);
        prop_assert_eq!(front.refresh_due(&key), None);

        prop_assert_eq!(front.lookup(&key, t0), Lookup::Absent);
        prop_assert_eq!(front.lookup(&key, t0 + ttl_ms - 1), Lookup::Absent);
        prop_assert_eq!(front.in_flight(), 0);

        let at_expiry = t0 + ttl_ms;
        prop_assert_eq!(front.lookup(&key, at_expiry), Lookup::Fetch { serve: None });
        let found = front.complete(&key, Fetched::Found { value, ttl_ms: 60_000 }, at_expiry);
        prop_assert_eq!(found.answer, Answer::Found(value));
        prop_assert_eq!(front.bindings(), 1);
        prop_assert_eq!(front.lookup(&key, at_expiry), Lookup::Fresh(value));
    }

    #[test]
    fn unavailable_upstream_yields_unknown_without_binding_and_badged_offline_with_binding(
        requester in any::<[u8; 32]>(),
        name in prop::collection::vec(any::<u8>(), 0..64),
        t0 in 0u64..1_000_000_000,
        ttl_ms in 10u64..600_000,
        extra_stale_ms in 0u64..600_000,
        value in any::<u64>(),
    ) {
        let key = name_key(&name);
        let mut front: ResolverFront<u64> = ResolverFront::new(requester, 8);

        prop_assert_eq!(front.lookup(&key, t0), Lookup::Fetch { serve: None });
        let unknown = front.complete(&key, Fetched::Unavailable, t0);
        prop_assert_eq!(&unknown.answer, &Answer::Unknown);
        prop_assert!(!is_current(&unknown.answer));

        prop_assert_eq!(front.lookup(&key, t0), Lookup::Fetch { serve: None });
        let _ = front.complete(&key, Fetched::Found { value, ttl_ms }, t0);
        let Some(due) = front.refresh_due(&key) else {
            return Err(TestCaseError::fail("expected refresh_due after Found"));
        };

        prop_assert_eq!(front.lookup(&key, due), Lookup::Fetch { serve: Some(value) });
        let in_lease = front.complete(&key, Fetched::Unavailable, due);
        prop_assert_eq!(
            &in_lease.answer,
            &Answer::Offline(OfflineAnswer {
                value,
                staleness: Staleness::WithinLease { age_ms: due - t0 },
            })
        );
        prop_assert!(is_current(&in_lease.answer));

        let past = t0 + ttl_ms + extra_stale_ms;
        prop_assert_eq!(front.lookup(&key, past), Lookup::Fetch { serve: None });
        let stale = front.complete(&key, Fetched::Unavailable, past);
        prop_assert_eq!(
            &stale.answer,
            &Answer::Offline(OfflineAnswer {
                value,
                staleness: Staleness::Stale { age_ms: past - t0 },
            })
        );
        prop_assert!(!is_current(&stale.answer));
    }

    #[test]
    fn not_found_evicts_existing_verified_binding(
        requester in any::<[u8; 32]>(),
        name in prop::collection::vec(any::<u8>(), 0..64),
        t0_sec in 0u64..1_000_000,
        ttl_secs in 2u64..300,
        neg_ttl_secs in 1u64..300,
        value in any::<u64>(),
    ) {
        let t0 = t0_sec * 1_000;
        let ttl_ms = ttl_secs * 1_000;
        let key = name_key(&name);
        let mut front: ResolverFront<u64> = ResolverFront::new(requester, 8);

        let _ = front.lookup(&key, t0);
        let _ = front.complete(&key, Fetched::Found { value, ttl_ms }, t0);
        prop_assert_eq!(front.bindings(), 1);

        let t_exp = t0 + ttl_ms;
        prop_assert_eq!(front.lookup(&key, t_exp), Lookup::Fetch { serve: None });
        let done = front.complete(
            &key,
            Fetched::NotFound {
                ttl_ms: neg_ttl_secs * 1_000,
            },
            t_exp,
        );
        prop_assert_eq!(done.answer, Answer::NotFound);
        prop_assert_eq!(front.bindings(), 0);
        prop_assert_eq!(front.refresh_due(&key), None);
        prop_assert_eq!(front.lookup(&key, t_exp), Lookup::Absent);
    }

    #[test]
    fn max_bindings_clamps_zero_to_one_and_evicts_oldest_verified_first(
        requester in any::<[u8; 32]>(),
        cap in 0usize..6,
        count in 1usize..12,
        base_t in 0u64..1_000_000,
    ) {
        let effective_cap = cap.max(1);
        let mut front: ResolverFront<usize> = ResolverFront::new(requester, cap);

        let keys: Vec<[u8; 32]> = (0..count).map(|i| name_key(&i.to_be_bytes())).collect();
        for (i, key) in keys.iter().enumerate() {
            let now = base_t + (i as u64) * 100;
            let _ = front.lookup(key, now);
            let _ = front.complete(
                key,
                Fetched::Found {
                    value: i,
                    ttl_ms: 1_000_000,
                },
                now,
            );
            prop_assert!(front.bindings() <= effective_cap);
        }

        let expected_len = count.min(effective_cap);
        prop_assert_eq!(front.bindings(), expected_len);

        let evicted_prefix = count.saturating_sub(effective_cap);
        for (i, key) in keys.iter().enumerate() {
            if i < evicted_prefix {
                prop_assert_eq!(front.refresh_due(key), None);
            } else {
                prop_assert!(front.refresh_due(key).is_some());
            }
        }
    }
}

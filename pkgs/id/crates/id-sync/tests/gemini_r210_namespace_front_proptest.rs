//! Property-based tests for `id_sync::namespace_front` (Refs #22006).
//!
//! Covers deterministic `name_key` hashing, singleflight herd coalescing and
//! FIFO waiter delivery, refresh-ahead serving before lease expiry, negative
//! cache miss leasing and positive-binding override, offline staleness badges
//! (`WithinLease` vs. `Stale` vs. `Unknown`), and oldest-first binding
//! capacity eviction (including `max_bindings == 0` clamping to 1).

use id_sync::namespace_front::{Answer, Fetched, Lookup, ResolverFront, is_current, name_key};
use id_sync::namespace_refresh::{OfflineAnswer, Staleness};
use proptest::prelude::*;

proptest! {
    #[test]
    fn name_key_is_deterministic_and_distinguishes_distinct_inputs(
        a in proptest::collection::vec(any::<u8>(), 0..64),
        b in proptest::collection::vec(any::<u8>(), 0..64),
    ) {
        prop_assert_eq!(name_key(&a), name_key(&a));
        if a != b {
            prop_assert_ne!(name_key(&a), name_key(&b));
        }
    }

    #[test]
    fn singleflight_coalesces_waiters_in_fifo_order_and_caches_found(
        hub in any::<[u8; 32]>(),
        raw_name in proptest::collection::vec(any::<u8>(), 1..32),
        waiter_count in 0usize..=16,
        value in any::<u64>(),
        ttl_ms in 10_000u64..120_000,
    ) {
        let mut front: ResolverFront<u64> = ResolverFront::new(hub, 16);
        let key = name_key(&raw_name);

        prop_assert_eq!(front.in_flight(), 0);
        prop_assert_eq!(front.lookup(&key, 0), Lookup::Fetch { serve: None });
        prop_assert_eq!(front.in_flight(), 1);

        let mut waiters = Vec::with_capacity(waiter_count);
        for step in 0..waiter_count {
            match front.lookup(&key, step as u64 + 1) {
                Lookup::Wait {
                    waiter,
                    serve: None,
                } => waiters.push(waiter),
                other => {
                    return Err(TestCaseError::fail(format!(
                        "expected Lookup::Wait with serve=None, got {other:?}"
                    )));
                }
            }
        }
        prop_assert_eq!(front.in_flight(), 1);

        let completion = front.complete(&key, Fetched::Found { value, ttl_ms }, 100);
        prop_assert_eq!(&completion.answer, &Answer::Found(value));
        prop_assert!(is_current(&completion.answer));
        prop_assert_eq!(completion.waiters, waiters);
        prop_assert_eq!(front.in_flight(), 0);
        prop_assert_eq!(front.bindings(), 1);

        let Some(due) = front.refresh_due(&key) else {
            return Err(TestCaseError::fail("refresh_due must be Some after Found"));
        };
        prop_assert!(due >= 100);
        prop_assert!(due <= 100u64.saturating_add(ttl_ms));
        if due > 100 {
            prop_assert_eq!(front.lookup(&key, due - 1), Lookup::Fresh(value));
        }
    }

    #[test]
    fn refresh_ahead_serves_existing_binding_while_fetching_and_handles_outage(
        hub in any::<[u8; 32]>(),
        raw_name in proptest::collection::vec(any::<u8>(), 1..32),
        value in any::<u32>(),
        ttl_ms in 20_000u64..120_000,
    ) {
        let mut front: ResolverFront<u32> = ResolverFront::new(hub, 8);
        let key = name_key(&raw_name);
        let _ = front.lookup(&key, 0);
        let _ = front.complete(&key, Fetched::Found { value, ttl_ms }, 0);

        let Some(due) = front.refresh_due(&key) else {
            return Err(TestCaseError::fail("missing refresh_due"));
        };
        if due < ttl_ms {
            prop_assert_eq!(front.lookup(&key, due), Lookup::Fetch { serve: Some(value) });
            let wait_res = front.lookup(&key, due);
            let wait_serves_value = matches!(
                wait_res,
                Lookup::Wait {
                    serve: Some(v),
                    ..
                } if v == value
            );
            prop_assert!(wait_serves_value);

            // Outage while still within lease yields Offline(WithinLease) and is_current == true.
            let in_lease = front.complete(&key, Fetched::Unavailable, due);
            prop_assert!(is_current(&in_lease.answer));
            let in_lease_within_lease = matches!(
                in_lease.answer,
                Answer::Offline(OfflineAnswer {
                    value: v,
                    staleness: Staleness::WithinLease { .. }
                }) if v == value
            );
            prop_assert!(in_lease_within_lease);
        }

        // Outage at or after expiry yields Offline(Stale) and is_current == false.
        let after = ttl_ms.saturating_add(5);
        prop_assert_eq!(front.lookup(&key, after), Lookup::Fetch { serve: None });
        let stale = front.complete(&key, Fetched::Unavailable, after);
        prop_assert!(!is_current(&stale.answer));
        prop_assert_eq!(
            stale.answer,
            Answer::Offline(OfflineAnswer {
                value,
                staleness: Staleness::Stale { age_ms: after },
            })
        );
    }

    #[test]
    fn negative_miss_is_absent_until_ttl_and_overridden_by_found(
        hub in any::<[u8; 32]>(),
        raw_name in proptest::collection::vec(any::<u8>(), 1..32),
        ttl_secs in 1u64..30,
        value in any::<u32>(),
    ) {
        let mut front: ResolverFront<u32> = ResolverFront::new(hub, 8);
        let key = name_key(&raw_name);
        let ttl_ms = ttl_secs * 1_000;

        let _ = front.lookup(&key, 0);
        let done = front.complete(&key, Fetched::NotFound { ttl_ms }, 0);
        prop_assert_eq!(&done.answer, &Answer::NotFound);
        prop_assert!(is_current(&done.answer));
        prop_assert_eq!(front.bindings(), 0);

        prop_assert_eq!(front.lookup(&key, ttl_ms - 1), Lookup::Absent);
        prop_assert_eq!(front.lookup(&key, ttl_ms), Lookup::Fetch { serve: None });

        // Positive binding clears negative cache entry and becomes fresh.
        let found = front.complete(&key, Fetched::Found { value, ttl_ms: 60_000 }, ttl_ms);
        prop_assert_eq!(found.answer, Answer::Found(value));
        prop_assert_eq!(front.bindings(), 1);
        prop_assert_eq!(front.lookup(&key, ttl_ms + 1), Lookup::Fresh(value));
    }

    #[test]
    fn max_bindings_bound_evicts_oldest_first_and_clamps_zero_to_one(
        hub in any::<[u8; 32]>(),
        cap in 0usize..=6,
        inserts in 1usize..=12,
    ) {
        let effective_cap = cap.max(1);
        let mut front: ResolverFront<usize> = ResolverFront::new(hub, cap);
        let mut keys = Vec::with_capacity(inserts);

        for i in 0..inserts {
            let k = name_key(&i.to_be_bytes());
            keys.push(k);
            let _ = front.lookup(&k, i as u64);
            let _ = front.complete(
                &k,
                Fetched::Found {
                    value: i,
                    ttl_ms: 60_000,
                },
                i as u64,
            );
            prop_assert!(front.bindings() <= effective_cap);
        }

        let expected_kept = inserts.min(effective_cap);
        prop_assert_eq!(front.bindings(), expected_kept);

        let evicted_count = inserts.saturating_sub(effective_cap);
        for k in &keys[..evicted_count] {
            prop_assert_eq!(front.refresh_due(k), None);
        }
        for k in &keys[evicted_count..] {
            prop_assert!(front.refresh_due(k).is_some());
        }
    }

    #[test]
    fn unavailable_without_prior_binding_is_unknown_and_not_current(
        hub in any::<[u8; 32]>(),
        raw_name in proptest::collection::vec(any::<u8>(), 0..32),
        now in any::<u64>(),
    ) {
        let mut front: ResolverFront<u32> = ResolverFront::new(hub, 4);
        let key = name_key(&raw_name);
        prop_assert_eq!(front.lookup(&key, now), Lookup::Fetch { serve: None });
        let done = front.complete(&key, Fetched::Unavailable, now);
        prop_assert_eq!(&done.answer, &Answer::Unknown);
        prop_assert!(!is_current(&done.answer));
        prop_assert_eq!(front.bindings(), 0);
        prop_assert_eq!(front.in_flight(), 0);
    }
}

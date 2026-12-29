//! Property-based tests for `namespace_front::ResolverFront`, `name_key`, and `is_current`.
//!
//! Run 168 audit batch (`id-sync-audit-042450-namespace-front-v1`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::namespace_front::{Answer, Fetched, Lookup, ResolverFront, is_current, name_key};
use id_sync::namespace_refresh::Staleness;
use proptest::prelude::*;

proptest! {
    #[test]
    fn prop_name_key_deterministic_and_distinct_for_distinct_inputs(
        a in prop::collection::vec(any::<u8>(), 0..64),
        b in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let ka1 = name_key(&a);
        let ka2 = name_key(&a);
        prop_assert_eq!(ka1, ka2);
        if a != b {
            prop_assert_ne!(ka1, name_key(&b));
        }
    }

    #[test]
    fn prop_singleflight_coalesces_herd_and_delivers_waiters_in_order(
        requester in any::<[u8; 32]>(),
        raw_name in prop::collection::vec(any::<u8>(), 1..32),
        waiter_count in 0usize..24,
        value in any::<u32>(),
        t0 in 0u64..100_000,
        ttl_ms in 10_000u64..600_000,
    ) {
        let mut front: ResolverFront<u32> = ResolverFront::new(requester, 16);
        let key = name_key(&raw_name);

        prop_assert_eq!(front.lookup(&key, t0), Lookup::Fetch { serve: None });
        prop_assert_eq!(front.in_flight(), 1);

        let mut expected_waiters = Vec::with_capacity(waiter_count);
        for _ in 0..waiter_count {
            match front.lookup(&key, t0) {
                Lookup::Wait { waiter, serve: None } => expected_waiters.push(waiter),
                other => prop_assert!(false, "expected Lookup::Wait {{ serve: None }}, got {other:?}"),
            }
        }
        prop_assert_eq!(front.in_flight(), 1);

        let done = front.complete(&key, Fetched::Found { value, ttl_ms }, t0);
        prop_assert_eq!(&done.answer, &Answer::Found(value));
        prop_assert!(is_current(&done.answer));
        prop_assert_eq!(done.waiters, expected_waiters);
        prop_assert_eq!(front.in_flight(), 0);
        prop_assert_eq!(front.bindings(), 1);

        let due = front.refresh_due(&key);
        prop_assert!(due.is_some());
        if let Some(due_at) = due {
            if due_at > t0 {
                prop_assert_eq!(front.lookup(&key, t0), Lookup::Fresh(value));
            }
        }
    }

    #[test]
    fn prop_not_found_caches_absent_until_lease_and_replaces_binding(
        requester in any::<[u8; 32]>(),
        raw_name in prop::collection::vec(any::<u8>(), 1..32),
        base_sec in 1u64..10_000,
        ttl_secs in 1u64..120,
        val in any::<u32>(),
    ) {
        let mut front: ResolverFront<u32> = ResolverFront::new(requester, 8);
        let key = name_key(&raw_name);
        let t0 = base_sec * 1_000;
        let ttl_ms = ttl_secs * 1_000;

        // First store a binding, then replace it with NotFound
        let _ = front.lookup(&key, t0);
        let _ = front.complete(&key, Fetched::Found { value: val, ttl_ms: 60_000 }, t0);
        prop_assert_eq!(front.bindings(), 1);

        let done = front.complete(&key, Fetched::NotFound { ttl_ms }, t0);
        prop_assert_eq!(&done.answer, &Answer::NotFound);
        prop_assert!(is_current(&done.answer));
        prop_assert_eq!(front.bindings(), 0);
        prop_assert_eq!(front.refresh_due(&key), None);

        // Inside negative lease: Lookup::Absent
        prop_assert_eq!(front.lookup(&key, t0), Lookup::Absent);
        prop_assert_eq!(front.lookup(&key, t0 + ttl_ms - 1), Lookup::Absent);

        // At expiry: triggers new Fetch
        prop_assert_eq!(front.lookup(&key, t0 + ttl_ms), Lookup::Fetch { serve: None });
    }

    #[test]
    fn prop_unavailable_serves_offline_within_lease_vs_stale_and_unknown(
        requester in any::<[u8; 32]>(),
        raw_name in prop::collection::vec(any::<u8>(), 1..32),
        val in any::<u32>(),
        t0 in 0u64..100_000,
        ttl_ms in 2_000u64..120_000,
        extra_ms in 0u64..10_000,
    ) {
        let mut front: ResolverFront<u32> = ResolverFront::new(requester, 8);
        let key = name_key(&raw_name);

        // Never verified -> Answer::Unknown
        let _ = front.lookup(&key, t0);
        let unknown = front.complete(&key, Fetched::Unavailable, t0);
        prop_assert_eq!(&unknown.answer, &Answer::Unknown);
        prop_assert!(!is_current(&unknown.answer));

        // Verified -> Unavailable within lease is current
        let _ = front.lookup(&key, t0);
        let _ = front.complete(&key, Fetched::Found { value: val, ttl_ms }, t0);
        let within_t = t0 + (ttl_ms / 2);
        let within = front.complete(&key, Fetched::Unavailable, within_t);
        prop_assert!(is_current(&within.answer));
        match &within.answer {
            Answer::Offline(off) => {
                prop_assert_eq!(off.value, val);
                prop_assert!(matches!(off.staleness, Staleness::WithinLease { .. }), "expected Staleness::WithinLease");
            }
            other => prop_assert!(false, "expected Answer::Offline(WithinLease), got {other:?}"),
        }

        // Past lease -> Unavailable is stale and not current
        let stale_t = t0 + ttl_ms + extra_ms;
        let stale = front.complete(&key, Fetched::Unavailable, stale_t);
        prop_assert!(!is_current(&stale.answer));
        match &stale.answer {
            Answer::Offline(off) => {
                prop_assert_eq!(off.value, val);
                prop_assert!(matches!(off.staleness, Staleness::Stale { .. }), "expected Staleness::Stale");
            }
            other => prop_assert!(false, "expected Answer::Offline(Stale), got {other:?}"),
        }
    }

    #[test]
    fn prop_capacity_bound_enforced_and_oldest_evicted_first(
        requester in any::<[u8; 32]>(),
        cap in 0usize..6,
        total in 1usize..14,
    ) {
        let eff_cap = cap.max(1);
        let mut front: ResolverFront<usize> = ResolverFront::new(requester, cap);
        let keys: Vec<[u8; 32]> = (0..total)
            .map(|i| name_key(format!("item-{i}").as_bytes()))
            .collect();

        for (i, key) in keys.iter().enumerate() {
            let now = (i as u64) * 10;
            let _ = front.lookup(key, now);
            let _ = front.complete(
                key,
                Fetched::Found {
                    value: i,
                    ttl_ms: 60_000,
                },
                now,
            );
            prop_assert!(front.bindings() <= eff_cap);
        }

        let expected_kept = total.min(eff_cap);
        prop_assert_eq!(front.bindings(), expected_kept);

        let evicted_count = total.saturating_sub(eff_cap);
        for (i, key) in keys.iter().enumerate() {
            if i < evicted_count {
                prop_assert_eq!(front.refresh_due(key), None);
            } else {
                prop_assert!(front.refresh_due(key).is_some());
            }
        }
    }
}

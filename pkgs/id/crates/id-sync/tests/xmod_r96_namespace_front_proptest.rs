//! Property-based tests for `id_sync::namespace_front`.
//!
//! Covers key derivation determinism, bounded cache eviction by age,
//! singleflight waiter coalescing and ordering, stale-while-revalidating
//! refresh windows, negative-cache absorption and invalidation, and
//! offline fallback `is_current` semantics.
//!
//! Refs #4406, #22006.

use id_sync::namespace_front::{
    Answer, Fetched, Lookup, ResolverFront, is_current, name_key,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `name_key` is deterministic and domain-separated across distinct inputs.
    #[test]
    fn prop_name_key_deterministic_and_distinct(
        a in prop::collection::vec(any::<u8>(), 0..64),
        b in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        prop_assert_eq!(name_key(&a), name_key(&a));
        if a != b {
            prop_assert_ne!(name_key(&a), name_key(&b));
        }
    }

    /// `ResolverFront` clamps `max_bindings == 0` to `1`, never exceeds capacity,
    /// and evicts the oldest `verified_at` entries first.
    #[test]
    fn prop_capacity_bound_clamped_and_oldest_evicted(
        requester in any::<[u8; 32]>(),
        raw_cap in 0usize..=6,
        count in 1usize..=12,
        ttl_ms in 10_000u64..=100_000,
    ) {
        let cap = raw_cap.max(1);
        let mut front: ResolverFront<u64> = ResolverFront::new(requester, raw_cap);
        let keys: Vec<[u8; 32]> = (0..count)
            .map(|i| name_key(&i.to_le_bytes()))
            .collect();

        for (i, key) in keys.iter().enumerate() {
            let now = (i as u64 + 1) * 100;
            let _ = front.lookup(key, now);
            let comp = front.complete(
                key,
                Fetched::Found {
                    value: i as u64,
                    ttl_ms,
                },
                now,
            );
            prop_assert_eq!(comp.answer, Answer::Found(i as u64));
            prop_assert!(front.bindings() <= cap);
        }

        let expected_len = count.min(cap);
        prop_assert_eq!(front.bindings(), expected_len);
        prop_assert_eq!(front.in_flight(), 0);

        let kept_start = count.saturating_sub(cap);
        let check_now = (count as u64 + 1) * 100;
        for (i, key) in keys.iter().enumerate() {
            if i < kept_start {
                prop_assert_eq!(front.refresh_due(key), None);
            } else {
                prop_assert!(front.refresh_due(key).is_some());
                if let Some(due) = front.refresh_due(key) {
                    if check_now < due {
                        prop_assert_eq!(front.lookup(key, check_now), Lookup::Fresh(i as u64));
                    }
                }
            }
        }
    }

    /// Singleflight coalescing elects one leader, records waiters in arrival order,
    /// and clears `in_flight` on completion.
    #[test]
    fn prop_singleflight_coalescing_preserves_waiter_order_and_clears_inflight(
        requester in any::<[u8; 32]>(),
        name in prop::collection::vec(any::<u8>(), 1..32),
        extra_waiters in 0usize..=8,
        value in any::<u64>(),
        ttl_ms in 2_000u64..=60_000,
        now in 1_000u64..=50_000,
    ) {
        let key = name_key(&name);
        let mut front: ResolverFront<u64> = ResolverFront::new(requester, 4);

        prop_assert_eq!(front.lookup(&key, now), Lookup::Fetch { serve: None });
        prop_assert_eq!(front.in_flight(), 1);

        let mut expected_waiters = Vec::with_capacity(extra_waiters);
        for _ in 0..extra_waiters {
            match front.lookup(&key, now) {
                Lookup::Wait { waiter, serve } => {
                    prop_assert_eq!(serve, None);
                    prop_assert!(!expected_waiters.contains(&waiter));
                    expected_waiters.push(waiter);
                }
                other => {
                    prop_assert!(false, "expected Lookup::Wait, got {:?}", other);
                }
            }
        }
        prop_assert_eq!(front.in_flight(), 1);

        let comp = front.complete(&key, Fetched::Found { value, ttl_ms }, now);
        prop_assert_eq!(comp.waiters, expected_waiters);
        prop_assert_eq!(&comp.answer, &Answer::Found(value));
        prop_assert!(is_current(&comp.answer));
        prop_assert_eq!(front.in_flight(), 0);
    }

    /// Within the refresh window `[refresh_due, verified_at + ttl_ms)`, lookups
    /// trigger background revalidation while still serving the live binding.
    #[test]
    fn prop_fresh_then_refresh_window_serves_stale_while_revalidating(
        requester in any::<[u8; 32]>(),
        name in prop::collection::vec(any::<u8>(), 1..32),
        value in any::<u64>(),
        t0 in 1_000u64..=100_000,
        ttl_ms in 10_000u64..=120_000,
    ) {
        let key = name_key(&name);
        let mut front: ResolverFront<u64> = ResolverFront::new(requester, 4);

        let _ = front.lookup(&key, t0);
        let _ = front.complete(&key, Fetched::Found { value, ttl_ms }, t0);

        let Some(due) = front.refresh_due(&key) else {
            prop_assert!(false, "expected refresh_due to be Some after Found");
            return Ok(());
        };
        let lease_end = t0.saturating_add(ttl_ms);
        prop_assert!(due >= t0 && due <= lease_end);

        if due > t0 {
            prop_assert_eq!(front.lookup(&key, t0), Lookup::Fresh(value));
            prop_assert_eq!(front.lookup(&key, due - 1), Lookup::Fresh(value));
            prop_assert_eq!(front.in_flight(), 0);
        }

        if due < lease_end {
            prop_assert_eq!(
                front.lookup(&key, due),
                Lookup::Fetch { serve: Some(value) }
            );
            prop_assert_eq!(front.in_flight(), 1);
            match front.lookup(&key, due) {
                Lookup::Wait { serve, .. } => prop_assert_eq!(serve, Some(value)),
                other => prop_assert!(false, "expected Wait with live serve, got {:?}", other),
            }
        }
    }

    /// Negative caching absorbs lookups as `Lookup::Absent` within its TTL,
    /// forgets any prior binding, and clears once replaced by `Fetched::Found`.
    #[test]
    fn prop_negative_cache_absorbs_absent_and_clears_on_found(
        requester in any::<[u8; 32]>(),
        name in prop::collection::vec(any::<u8>(), 1..32),
        initial_val in any::<u64>(),
        new_val in any::<u64>(),
        t0_sec in 10u64..=10_000,
        neg_ttl_sec in 5u64..=60,
    ) {
        let key = name_key(&name);
        let mut front: ResolverFront<u64> = ResolverFront::new(requester, 4);
        let t0 = t0_sec * 1_000;

        // Seed a binding first, then replace it with NotFound.
        let _ = front.lookup(&key, t0);
        let _ = front.complete(
            &key,
            Fetched::Found {
                value: initial_val,
                ttl_ms: 30_000,
            },
            t0,
        );
        prop_assert_eq!(front.bindings(), 1);

        let comp = front.complete(
            &key,
            Fetched::NotFound {
                ttl_ms: neg_ttl_sec * 1_000,
            },
            t0,
        );
        prop_assert_eq!(&comp.answer, &Answer::NotFound);
        prop_assert!(is_current(&comp.answer));
        prop_assert_eq!(front.bindings(), 0);
        prop_assert_eq!(front.refresh_due(&key), None);

        // Lookup within negative TTL returns Absent without starting a fetch.
        prop_assert_eq!(front.lookup(&key, t0 + 1_000), Lookup::Absent);
        prop_assert_eq!(front.in_flight(), 0);

        // After negative TTL expires, lookup starts a new fetch; Found clears negative cache.
        let after_neg = (t0_sec + neg_ttl_sec + 1) * 1_000;
        prop_assert_eq!(front.lookup(&key, after_neg), Lookup::Fetch { serve: None });
        let comp2 = front.complete(
            &key,
            Fetched::Found {
                value: new_val,
                ttl_ms: 60_000,
            },
            after_neg,
        );
        prop_assert_eq!(comp2.answer, Answer::Found(new_val));
        prop_assert_eq!(front.bindings(), 1);
    }

    /// `Fetched::Unavailable` returns `Answer::Unknown` when uncached, and
    /// `Answer::Offline` whose `is_current` tracks whether `now` is within the lease.
    #[test]
    fn prop_unavailable_offline_fallback_and_is_current_contract(
        requester in any::<[u8; 32]>(),
        name in prop::collection::vec(any::<u8>(), 1..32),
        value in any::<u64>(),
        t0 in 1_000u64..=50_000,
        ttl_ms in 2_000u64..=30_000,
        extra_past_lease in 0u64..=10_000,
    ) {
        let key = name_key(&name);
        let mut front: ResolverFront<u64> = ResolverFront::new(requester, 4);

        // Never verified -> Unknown (not current).
        let _ = front.lookup(&key, t0);
        let comp_unknown = front.complete(&key, Fetched::Unavailable, t0);
        prop_assert_eq!(&comp_unknown.answer, &Answer::Unknown);
        prop_assert!(!is_current(&comp_unknown.answer));

        // Verify a binding, then simulate Unavailable within lease and beyond lease.
        let _ = front.lookup(&key, t0);
        let _ = front.complete(&key, Fetched::Found { value, ttl_ms }, t0);

        let within_t = t0 + (ttl_ms / 2);
        let comp_within = front.complete(&key, Fetched::Unavailable, within_t);
        prop_assert!(matches!(comp_within.answer, Answer::Offline(_)));
        prop_assert!(is_current(&comp_within.answer));

        let beyond_t = t0.saturating_add(ttl_ms).saturating_add(extra_past_lease);
        let comp_beyond = front.complete(&key, Fetched::Unavailable, beyond_t);
        prop_assert!(matches!(comp_beyond.answer, Answer::Offline(_)));
        prop_assert!(!is_current(&comp_beyond.answer));
    }
}

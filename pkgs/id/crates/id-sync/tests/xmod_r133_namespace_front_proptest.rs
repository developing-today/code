//! Property-based tests for `namespace_front` (#22006).
//!
//! Covers singleflight herd collapse and refresh-ahead windows, offline
//! staleness and negative-cache hit behavior, and bounded age-ordered
//! eviction invariants.

use id_sync::namespace_front::{Answer, Fetched, Lookup, ResolverFront, is_current, name_key};
use proptest::prelude::*;

proptest! {
    #[test]
    fn singleflight_herd_collapse_and_fresh_window_invariants(
        requester in any::<[u8; 32]>(),
        name in prop::collection::vec(any::<u8>(), 1..=64),
        waiter_count in 1usize..=8,
        value in any::<u64>(),
        t0 in 0u64..=100_000,
        ttl_ms in 10_000u64..=600_000,
    ) {
        let key = name_key(&name);
        prop_assert_eq!(key, name_key(&name));

        let mut front: ResolverFront<u64> = ResolverFront::new(requester, 16);
        prop_assert_eq!(front.bindings(), 0);
        prop_assert_eq!(front.in_flight(), 0);

        // First lookup leads; subsequent lookups wait on the same flight.
        prop_assert_eq!(front.lookup(&key, t0), Lookup::Fetch { serve: None });
        prop_assert_eq!(front.in_flight(), 1);

        let mut expected_waiters = Vec::with_capacity(waiter_count);
        for _ in 0..waiter_count {
            match front.lookup(&key, t0) {
                Lookup::Wait { waiter, serve } => {
                    prop_assert_eq!(serve, None);
                    expected_waiters.push(waiter);
                }
                other => {
                    prop_assert!(false, "expected Wait, got {:?}", other);
                    return Ok(());
                }
            }
        }
        prop_assert_eq!(front.in_flight(), 1);

        let completion = front.complete(&key, Fetched::Found { value, ttl_ms }, t0);
        prop_assert_eq!(&completion.answer, &Answer::Found(value));
        prop_assert!(is_current(&completion.answer));
        prop_assert_eq!(completion.waiters, expected_waiters);
        prop_assert_eq!(front.in_flight(), 0);
        prop_assert_eq!(front.bindings(), 1);

        let due = match front.refresh_due(&key) {
            Some(ts) => ts,
            None => {
                prop_assert!(false, "cached key missing refresh_due");
                return Ok(());
            }
        };
        let expires_at = t0.saturating_add(ttl_ms);
        prop_assert!(due >= t0 && due <= expires_at);

        // Strictly before refresh_due is served Fresh without starting a flight.
        if due > t0 {
            prop_assert_eq!(front.lookup(&key, due - 1), Lookup::Fresh(value));
            prop_assert_eq!(front.in_flight(), 0);
        }

        // Between refresh_due and expiry triggers refresh-ahead while still serving current value.
        if due < expires_at {
            prop_assert_eq!(front.lookup(&key, due), Lookup::Fetch { serve: Some(value) });
            match front.lookup(&key, due) {
                Lookup::Wait { serve, .. } => prop_assert_eq!(serve, Some(value)),
                other => {
                    prop_assert!(false, "expected Wait during refresh-ahead, got {:?}", other);
                    return Ok(());
                }
            }
        }
    }

    #[test]
    fn offline_staleness_and_negative_cache_invariants(
        requester in any::<[u8; 32]>(),
        name in prop::collection::vec(any::<u8>(), 1..=32),
        value in any::<u64>(),
        t0_secs in 10u64..=10_000,
        ttl_secs in 10u64..=1_000,
        neg_ttl_secs in 5u64..=60,
    ) {
        let key = name_key(&name);
        let t0 = t0_secs * 1000;
        let ttl_ms = ttl_secs * 1000;
        let mut front: ResolverFront<u64> = ResolverFront::new(requester, 8);

        // Unavailable on an unseen key yields Answer::Unknown (not current).
        let _ = front.lookup(&key, t0);
        let unknown = front.complete(&key, Fetched::Unavailable, t0);
        prop_assert_eq!(&unknown.answer, &Answer::Unknown);
        prop_assert!(!is_current(&unknown.answer));

        // Seed a verified binding.
        let _ = front.lookup(&key, t0);
        let _ = front.complete(&key, Fetched::Found { value, ttl_ms }, t0);

        // Unavailable while within lease yields Offline(WithinLease) which is current.
        let mid = t0 + (ttl_ms / 2);
        let offline_within = front.complete(&key, Fetched::Unavailable, mid);
        prop_assert!(matches!(offline_within.answer, Answer::Offline(_)));
        prop_assert!(is_current(&offline_within.answer));

        // Unavailable after lease expiry yields Offline(Expired) which is NOT current.
        let past = t0 + ttl_ms + 1;
        let offline_expired = front.complete(&key, Fetched::Unavailable, past);
        prop_assert!(matches!(offline_expired.answer, Answer::Offline(_)));
        prop_assert!(!is_current(&offline_expired.answer));

        // NotFound forgets the binding and serves Absent from the negative cache.
        let neg_t = past + 1000;
        let nf = front.complete(
            &key,
            Fetched::NotFound {
                ttl_ms: neg_ttl_secs * 1000,
            },
            neg_t,
        );
        prop_assert_eq!(&nf.answer, &Answer::NotFound);
        prop_assert!(is_current(&nf.answer));
        prop_assert_eq!(front.bindings(), 0);
        prop_assert_eq!(front.lookup(&key, neg_t + 500), Lookup::Absent);
        prop_assert_eq!(front.in_flight(), 0);
    }

    #[test]
    fn capacity_eviction_and_minimum_bound_invariants(
        requester in any::<[u8; 32]>(),
        requested_cap in 0usize..=6,
        n_keys in 1usize..=12,
    ) {
        let effective_cap = requested_cap.max(1);
        let mut front: ResolverFront<usize> = ResolverFront::new(requester, requested_cap);
        let keys: Vec<[u8; 32]> = (0..n_keys)
            .map(|i| name_key(format!("host-{i}.example").as_bytes()))
            .collect();

        for (idx, key) in keys.iter().enumerate() {
            let now = (idx as u64 + 1) * 1000;
            let _ = front.lookup(key, now);
            let _ = front.complete(
                key,
                Fetched::Found {
                    value: idx,
                    ttl_ms: 600_000,
                },
                now,
            );
            prop_assert_eq!(front.bindings(), (idx + 1).min(effective_cap));
        }

        let evicted_count = n_keys.saturating_sub(effective_cap);
        for (idx, key) in keys.iter().enumerate() {
            if idx < evicted_count {
                prop_assert_eq!(front.refresh_due(key), None);
            } else {
                prop_assert!(front.refresh_due(key).is_some());
            }
        }
    }
}

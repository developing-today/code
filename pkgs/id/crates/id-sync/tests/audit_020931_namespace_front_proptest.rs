//! Property-based tests for `namespace_front::ResolverFront` caching, singleflight, and staleness invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::namespace_front::{Answer, Fetched, Lookup, ResolverFront, is_current, name_key};
use id_sync::namespace_refresh::Staleness;
use proptest::prelude::*;

proptest! {
    #[test]
    fn name_key_is_deterministic_and_separates_distinct_names(
        a in prop::collection::vec(any::<u8>(), 0..64),
        b in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        prop_assert_eq!(name_key(&a), name_key(&a));
        if a != b {
            prop_assert_ne!(name_key(&a), name_key(&b));
        }
    }

    #[test]
    fn singleflight_coalesces_waiters_and_drains_on_complete(
        requester in any::<[u8; 32]>(),
        name in prop::collection::vec(any::<u8>(), 1..32),
        waiter_count in 0_usize..12,
        value in any::<u64>(),
        now in 10_000_u64..1_000_000_000,
        ttl_ms in 10_000_u64..300_000,
    ) {
        let mut front: ResolverFront<u64> = ResolverFront::new(requester, 16);
        let key = name_key(&name);

        prop_assert_eq!(front.lookup(&key, now), Lookup::Fetch { serve: None });
        prop_assert_eq!(front.in_flight(), 1);

        let mut seen_waiters = Vec::with_capacity(waiter_count);
        for _ in 0..waiter_count {
            match front.lookup(&key, now) {
                Lookup::Wait { waiter, serve } => {
                    prop_assert_eq!(serve, None);
                    seen_waiters.push(waiter);
                }
                other => prop_assert!(false, "expected Wait, got {other:?}"),
            }
        }
        prop_assert_eq!(front.in_flight(), 1);

        let done = front.complete(&key, Fetched::Found { value, ttl_ms }, now);
        prop_assert_eq!(done.waiters, seen_waiters);
        prop_assert_eq!(&done.answer, &Answer::Found(value));
        prop_assert!(is_current(&done.answer));
        prop_assert_eq!(front.in_flight(), 0);
        prop_assert_eq!(front.bindings(), 1);
    }

    #[test]
    fn capacity_bound_holds_and_zero_capacity_clamps_to_one(
        requester in any::<[u8; 32]>(),
        max_bindings in 0_usize..8,
        insert_count in 1_usize..20,
    ) {
        let mut front: ResolverFront<usize> = ResolverFront::new(requester, max_bindings);
        let effective_cap = max_bindings.max(1);

        for idx in 0..insert_count {
            let key = name_key(&idx.to_le_bytes());
            let ts = 10_000_u64.saturating_add((idx as u64).saturating_mul(1_000));
            let _ = front.lookup(&key, ts);
            let _ = front.complete(
                &key,
                Fetched::Found {
                    value: idx,
                    ttl_ms: 60_000,
                },
                ts,
            );
            prop_assert!(front.bindings() <= effective_cap);
        }
        prop_assert_eq!(front.bindings(), insert_count.min(effective_cap));
    }

    #[test]
    fn refresh_ahead_expiry_and_offline_fallback_follow_lease(
        requester in any::<[u8; 32]>(),
        name in prop::collection::vec(any::<u8>(), 1..32),
        value in any::<u64>(),
        t0 in 10_000_u64..1_000_000_000,
        ttl_ms in 10_000_u64..300_000,
    ) {
        let mut front: ResolverFront<u64> = ResolverFront::new(requester, 8);
        let key = name_key(&name);

        let _ = front.lookup(&key, t0);
        let _ = front.complete(&key, Fetched::Found { value, ttl_ms }, t0);

        let due = front.refresh_due(&key).expect("binding has refresh_due");
        prop_assert!(due >= t0);
        prop_assert!(due <= t0.saturating_add(ttl_ms));

        if t0 < due {
            prop_assert_eq!(front.lookup(&key, t0), Lookup::Fresh(value));
        }

        if due < t0.saturating_add(ttl_ms) {
            prop_assert_eq!(
                front.lookup(&key, due),
                Lookup::Fetch { serve: Some(value) }
            );
            let offline_within = front.complete(&key, Fetched::Unavailable, due);
            prop_assert!(matches!(
                offline_within.answer,
                Answer::Offline(ref ans) if matches!(ans.staleness, Staleness::WithinLease { .. })
            ), "expected Offline answer with WithinLease staleness");
            prop_assert!(is_current(&offline_within.answer));
        }

        let after_expiry = t0.saturating_add(ttl_ms).saturating_add(1);
        prop_assert_eq!(
            front.lookup(&key, after_expiry),
            Lookup::Fetch { serve: None }
        );
        let offline_stale = front.complete(&key, Fetched::Unavailable, after_expiry);
        prop_assert!(matches!(offline_stale.answer, Answer::Offline(_)));
        prop_assert!(!is_current(&offline_stale.answer));
    }
}

#[test]
fn negative_cache_and_unknown_offline_boundaries() {
    let mut front: ResolverFront<u32> = ResolverFront::new([7_u8; 32], 4);
    let key = name_key(b"missing-world");
    let t0 = 100_000_u64;

    assert_eq!(front.lookup(&key, t0), Lookup::Fetch { serve: None });
    let unknown = front.complete(&key, Fetched::Unavailable, t0);
    assert_eq!(unknown.answer, Answer::Unknown);
    assert!(!is_current(&unknown.answer));

    assert_eq!(front.lookup(&key, t0), Lookup::Fetch { serve: None });
    let not_found = front.complete(&key, Fetched::NotFound { ttl_ms: 30_000 }, t0);
    assert_eq!(not_found.answer, Answer::NotFound);
    assert!(is_current(&not_found.answer));
    assert_eq!(front.bindings(), 0);

    assert_eq!(front.lookup(&key, t0 + 1_000), Lookup::Absent);
    assert_eq!(
        front.lookup(&key, t0 + 60_000),
        Lookup::Fetch { serve: None }
    );
}

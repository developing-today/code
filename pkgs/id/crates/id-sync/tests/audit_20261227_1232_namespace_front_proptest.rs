//! ABI.md drift-audit note (2027-01-02): pure Rust host-side property test.
//! Verifies `id_sync::namespace_front::{Answer, Fetched, Lookup, ResolverFront,
//! is_current, name_key}` only; defines no `wasm32` `web_*` exports, `plaza_*`
//! guest ABI v1 symbols, or `roc_init`/`roc_update`/`roc_view` stdio callbacks.
//! Property-based tests for `id_sync::namespace_front` (#4406, #25105).
//!
//! Covers `name_key` determinism/injectivity, `ResolverFront` singleflight
//! waiter coalescing, fresh-lease serving, negative-cache `Lookup::Absent`
//! handling, offline staleness `is_current` transitions, and bounded LRU
//! eviction with the `max_bindings >= 1` floor.

use id_sync::namespace_front::{Answer, Fetched, Lookup, ResolverFront, is_current, name_key};
use proptest::prelude::*;

proptest! {
    #[test]
    fn name_key_is_deterministic_and_separates_distinct_names(
        a in prop::collection::vec(any::<u8>(), 0..=64),
        b in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        prop_assert_eq!(name_key(&a), name_key(&a));
        if a != b {
            prop_assert_ne!(name_key(&a), name_key(&b));
        }
    }

    #[test]
    fn singleflight_coalesces_waiters_and_serves_fresh_binding(
        requester in any::<[u8; 32]>(),
        raw_name in prop::collection::vec(any::<u8>(), 1..=32),
        value in any::<u64>(),
        waiter_count in 1_usize..=8,
        now in 0_u64..=1_000_000,
        ttl_ms in 10_000_u64..=600_000,
    ) {
        let key = name_key(&raw_name);
        let mut front: ResolverFront<u64> = ResolverFront::new(requester, 16);

        prop_assert_eq!(front.bindings(), 0);
        prop_assert_eq!(front.in_flight(), 0);
        prop_assert_eq!(front.lookup(&key, now), Lookup::Fetch { serve: None });
        prop_assert_eq!(front.in_flight(), 1);

        let mut expected_waiters = Vec::with_capacity(waiter_count);
        for _ in 0..waiter_count {
            match front.lookup(&key, now) {
                Lookup::Wait { waiter, serve } => {
                    prop_assert_eq!(serve, None);
                    expected_waiters.push(waiter);
                }
                other => {
                    return Err(TestCaseError::fail(format!(
                        "expected Lookup::Wait while in flight, got {other:?}"
                    )));
                }
            }
        }

        let completion = front.complete(&key, Fetched::Found { value, ttl_ms }, now);
        prop_assert_eq!(completion.waiters, expected_waiters);
        prop_assert_eq!(&completion.answer, &Answer::Found(value));
        prop_assert!(is_current(&completion.answer));
        prop_assert_eq!(front.in_flight(), 0);
        prop_assert_eq!(front.bindings(), 1);

        if let Some(due) = front.refresh_due(&key)
            && now < due
        {
            prop_assert_eq!(front.lookup(&key, now), Lookup::Fresh(value));
        }
    }

    #[test]
    fn not_found_caches_absent_until_negative_ttl_expires(
        requester in any::<[u8; 32]>(),
        raw_name in prop::collection::vec(any::<u8>(), 1..=32),
        now in 0_u64..=1_000_000,
        ttl_ms in 2_000_u64..=60_000,
    ) {
        let key = name_key(&raw_name);
        let mut front: ResolverFront<u64> = ResolverFront::new(requester, 8);

        prop_assert_eq!(front.lookup(&key, now), Lookup::Fetch { serve: None });
        let completion = front.complete(&key, Fetched::NotFound { ttl_ms }, now);
        prop_assert_eq!(&completion.answer, &Answer::NotFound);
        prop_assert!(is_current(&completion.answer));
        prop_assert_eq!(front.bindings(), 0);

        // Within the negative lease, lookups answer Absent without starting a flight.
        prop_assert_eq!(front.lookup(&key, now), Lookup::Absent);
        prop_assert_eq!(front.in_flight(), 0);

        // Once strictly past the negative lease, lookups resume fetching.
        let after_expiry = now.saturating_add(ttl_ms).saturating_add(2_000);
        prop_assert_eq!(front.lookup(&key, after_expiry), Lookup::Fetch { serve: None });
    }

    #[test]
    fn unavailable_answers_unknown_when_cold_and_offline_after_verified_binding(
        requester in any::<[u8; 32]>(),
        raw_name in prop::collection::vec(any::<u8>(), 1..=32),
        value in any::<u64>(),
        now in 0_u64..=1_000_000,
        ttl_ms in 10_000_u64..=120_000,
    ) {
        let key = name_key(&raw_name);
        let mut front: ResolverFront<u64> = ResolverFront::new(requester, 8);

        // Cold Unavailable -> Answer::Unknown (not current).
        prop_assert_eq!(front.lookup(&key, now), Lookup::Fetch { serve: None });
        let cold = front.complete(&key, Fetched::Unavailable, now);
        prop_assert_eq!(&cold.answer, &Answer::Unknown);
        prop_assert!(!is_current(&cold.answer));

        // Populate a verified binding.
        prop_assert_eq!(front.lookup(&key, now), Lookup::Fetch { serve: None });
        let found = front.complete(&key, Fetched::Found { value, ttl_ms }, now);
        prop_assert_eq!(found.answer, Answer::Found(value));

        // Trigger refresh-ahead inside lease and fail upstream -> Offline WithinLease (current).
        let Some(due) = front.refresh_due(&key) else {
            return Err(TestCaseError::fail("verified binding must have refresh_due"));
        };
        if due < now.saturating_add(ttl_ms) {
            prop_assert_eq!(
                front.lookup(&key, due),
                Lookup::Fetch { serve: Some(value) }
            );
            let within = front.complete(&key, Fetched::Unavailable, due);
            prop_assert!(matches!(within.answer, Answer::Offline(_)));
            prop_assert!(is_current(&within.answer));
        }

        // Past lease expiry -> Offline Expired (not current).
        let expired_at = now.saturating_add(ttl_ms).saturating_add(1);
        prop_assert_eq!(front.lookup(&key, expired_at), Lookup::Fetch { serve: None });
        let stale = front.complete(&key, Fetched::Unavailable, expired_at);
        prop_assert!(matches!(stale.answer, Answer::Offline(_)));
        prop_assert!(!is_current(&stale.answer));
    }

    #[test]
    fn bounded_capacity_enforces_max_bindings_and_minimum_floor_of_one(
        requester in any::<[u8; 32]>(),
        requested_cap in 0_usize..=6,
        keys in prop::collection::vec(any::<[u8; 32]>(), 1..=16),
    ) {
        let effective_cap = requested_cap.max(1);
        let mut front: ResolverFront<u64> = ResolverFront::new(requester, requested_cap);

        for (idx, key) in keys.into_iter().enumerate() {
            let step = u64::try_from(idx).unwrap_or(u64::MAX);
            let now = step.saturating_mul(1_000);
            let _ = front.lookup(&key, now);
            let _ = front.complete(
                &key,
                Fetched::Found {
                    value: step,
                    ttl_ms: 60_000,
                },
                now,
            );
            prop_assert!(front.bindings() <= effective_cap);
            prop_assert!(front.bindings() >= 1);
        }
    }
}

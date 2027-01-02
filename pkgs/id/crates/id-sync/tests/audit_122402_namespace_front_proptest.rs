//! ABI.md drift-audit note (2027-01-02): pure Rust host-side property test.
//! Verifies `id_sync::namespace_front::{Answer, Fetched, Lookup, ResolverFront,
//! is_current, name_key}` only; defines no `wasm32` `web_*` exports, `plaza_*`
//! guest ABI v1 symbols, or `roc_init`/`roc_update`/`roc_view` stdio callbacks.
//! Property-based audit tests for `id_sync::namespace_front` (Refs #22006).

use id_sync::namespace_front::{Answer, Fetched, Lookup, ResolverFront, is_current, name_key};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn prop_name_key_deterministic_and_injective_on_distinct_inputs(
        a in prop::collection::vec(any::<u8>(), 0..64),
        b in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        prop_assert_eq!(name_key(&a), name_key(&a));
        if a != b {
            prop_assert_ne!(name_key(&a), name_key(&b));
        }
    }

    #[test]
    fn prop_singleflight_lead_wait_and_complete_found(
        requester in any::<[u8; 32]>(),
        name in prop::collection::vec(any::<u8>(), 1..32),
        waiter_count in 0usize..12,
        now in 0u64..1_000_000,
        ttl_ms in 10_000u64..600_000,
        value in any::<u64>(),
    ) {
        let mut front: ResolverFront<u64> = ResolverFront::new(requester, 16);
        let key = name_key(&name);

        prop_assert_eq!(front.lookup(&key, now), Lookup::Fetch { serve: None });
        prop_assert_eq!(front.in_flight(), 1);

        let mut expected_waiters = Vec::with_capacity(waiter_count);
        for _ in 0..waiter_count {
            match front.lookup(&key, now) {
                Lookup::Wait { waiter, serve } => {
                    prop_assert!(serve.is_none());
                    expected_waiters.push(waiter);
                }
                other => {
                    return Err(TestCaseError::fail(format!("expected Wait, got {other:?}")));
                }
            }
        }
        prop_assert_eq!(front.in_flight(), 1);

        let completion = front.complete(&key, Fetched::Found { value, ttl_ms }, now);
        prop_assert_eq!(&completion.answer, &Answer::Found(value));
        prop_assert!(is_current(&completion.answer));
        prop_assert_eq!(completion.waiters, expected_waiters);
        prop_assert_eq!(front.in_flight(), 0);
        prop_assert_eq!(front.bindings(), 1);

        // Immediately after completion, before refresh_due, lookup is Fresh.
        if let Some(due) = front.refresh_due(&key) {
            if now < due {
                prop_assert_eq!(front.lookup(&key, now), Lookup::Fresh(value));
            }
        }
    }

    #[test]
    fn prop_refresh_ahead_serves_binding_without_stalling(
        requester in any::<[u8; 32]>(),
        name in prop::collection::vec(any::<u8>(), 1..32),
        now in 0u64..1_000_000,
        ttl_ms in 20_000u64..600_000,
        value in any::<u64>(),
    ) {
        let mut front: ResolverFront<u64> = ResolverFront::new(requester, 8);
        let key = name_key(&name);

        let _ = front.lookup(&key, now);
        let _ = front.complete(&key, Fetched::Found { value, ttl_ms }, now);

        let Some(due) = front.refresh_due(&key) else {
            return Err(TestCaseError::fail("missing refresh_due after Found"));
        };
        let expiry = now.saturating_add(ttl_ms);
        prop_assume!(due < expiry);

        // At refresh_due (inside lease), leader gets Fetch with serve: Some(value),
        // and waiter gets Wait with serve: Some(value).
        prop_assert_eq!(front.lookup(&key, due), Lookup::Fetch { serve: Some(value) });
        match front.lookup(&key, due) {
            Lookup::Wait { serve, .. } => prop_assert_eq!(serve, Some(value)),
            other => {
                return Err(TestCaseError::fail(format!("expected Wait with serve, got {other:?}")));
            }
        }
    }

    #[test]
    fn prop_not_found_caches_absence_and_found_clears_it(
        requester in any::<[u8; 32]>(),
        name in prop::collection::vec(any::<u8>(), 1..32),
        base_sec in 0u64..100_000,
        neg_ttl_sec in 2u64..300,
        value in any::<u64>(),
    ) {
        let mut front: ResolverFront<u64> = ResolverFront::new(requester, 8);
        let key = name_key(&name);
        let now_ms = base_sec.saturating_mul(1_000);
        let ttl_ms = neg_ttl_sec.saturating_mul(1_000);

        let _ = front.lookup(&key, now_ms);
        let comp = front.complete(&key, Fetched::NotFound { ttl_ms }, now_ms);
        prop_assert_eq!(&comp.answer, &Answer::NotFound);
        prop_assert!(is_current(&comp.answer));
        prop_assert_eq!(front.bindings(), 0);

        // Inside negative TTL, lookup returns Absent without starting a flight.
        prop_assert_eq!(front.lookup(&key, now_ms), Lookup::Absent);
        prop_assert_eq!(front.in_flight(), 0);

        // After negative TTL expires, lookup starts a new Fetch and Found clears negative cache.
        let after_ms = now_ms.saturating_add(ttl_ms).saturating_add(1_000);
        prop_assert_eq!(front.lookup(&key, after_ms), Lookup::Fetch { serve: None });
        let found = front.complete(&key, Fetched::Found { value, ttl_ms: 60_000 }, after_ms);
        prop_assert_eq!(found.answer, Answer::Found(value));
        prop_assert_eq!(front.bindings(), 1);
    }

    #[test]
    fn prop_unavailable_returns_unknown_then_offline_after_verified(
        requester in any::<[u8; 32]>(),
        name in prop::collection::vec(any::<u8>(), 1..32),
        now in 0u64..500_000,
        ttl_ms in 10_000u64..100_000,
        value in any::<u64>(),
    ) {
        let mut front: ResolverFront<u64> = ResolverFront::new(requester, 8);
        let key = name_key(&name);

        let _ = front.lookup(&key, now);
        let first = front.complete(&key, Fetched::Unavailable, now);
        prop_assert_eq!(&first.answer, &Answer::Unknown);
        prop_assert!(!is_current(&first.answer));

        let _ = front.lookup(&key, now);
        let _ = front.complete(&key, Fetched::Found { value, ttl_ms }, now);

        // Later unavailable within lease yields Offline and is_current == true.
        let within = now.saturating_add(ttl_ms / 2);
        let comp_within = front.complete(&key, Fetched::Unavailable, within);
        prop_assert!(matches!(comp_within.answer, Answer::Offline(_)));
        prop_assert!(is_current(&comp_within.answer));

        // Later unavailable past lease yields Offline and is_current == false.
        let past = now.saturating_add(ttl_ms).saturating_add(1);
        let comp_past = front.complete(&key, Fetched::Unavailable, past);
        prop_assert!(matches!(comp_past.answer, Answer::Offline(_)));
        prop_assert!(!is_current(&comp_past.answer));
    }

    #[test]
    fn prop_max_bindings_ceiling_never_exceeded(
        requester in any::<[u8; 32]>(),
        cap in 0usize..8,
        insert_count in 1usize..20,
    ) {
        let mut front: ResolverFront<usize> = ResolverFront::new(requester, cap);
        let effective_cap = cap.max(1);

        for idx in 0..insert_count {
            let key = name_key(&idx.to_be_bytes());
            let Ok(now) = u64::try_from(idx.saturating_mul(10)) else {
                return Err(TestCaseError::fail("now exceeds u64"));
            };
            let _ = front.complete(&key, Fetched::Found { value: idx, ttl_ms: 60_000 }, now);
            prop_assert!(front.bindings() <= effective_cap);
        }
        prop_assert_eq!(front.bindings(), insert_count.min(effective_cap));
    }
}

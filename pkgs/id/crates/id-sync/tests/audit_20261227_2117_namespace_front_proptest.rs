//! Property-based tests for [`id_sync::namespace_front`] invariants.
//!
//! Covers [`name_key`] determinism and collision freedom, singleflight leader
//! and waiter ordering, refresh-ahead serving, `max_bindings` eviction bounds,
//! negative caching on [`Fetched::NotFound`], and offline staleness semantics.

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
    fn singleflight_leads_once_and_returns_waiters_in_arrival_order(
        requester in any::<[u8; 32]>(),
        key in any::<[u8; 32]>(),
        now in 0u64..=1_000_000_000u64,
        ttl_ms in 10_000u64..=3_600_000u64,
        extra_waiters in 0usize..=12,
        value in any::<u64>(),
    ) {
        let mut front = ResolverFront::new(requester, 16);
        prop_assert_eq!(front.lookup(&key, now), Lookup::Fetch { serve: None });
        prop_assert_eq!(front.in_flight(), 1);

        let mut expected_waiters = Vec::with_capacity(extra_waiters);
        for _ in 0..extra_waiters {
            match front.lookup(&key, now) {
                Lookup::Wait { waiter, serve } => {
                    prop_assert!(serve.is_none());
                    expected_waiters.push(waiter);
                }
                other => {
                    return Err(TestCaseError::fail(format!(
                        "expected Lookup::Wait while in flight, got {other:?}"
                    )));
                }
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
    fn fresh_hit_before_refresh_due_and_refresh_ahead_serves_binding(
        requester in any::<[u8; 32]>(),
        key in any::<[u8; 32]>(),
        now in 0u64..=1_000_000_000u64,
        ttl_ms in 10_000u64..=3_600_000u64,
        value in any::<u64>(),
    ) {
        let mut front = ResolverFront::new(requester, 8);
        let _ = front.lookup(&key, now);
        let _ = front.complete(&key, Fetched::Found { value, ttl_ms }, now);

        let Some(due) = front.refresh_due(&key) else {
            return Err(TestCaseError::fail("held binding must report refresh_due"));
        };
        let expiry = now.saturating_add(ttl_ms);
        prop_assert!(due >= now);
        prop_assert!(due <= expiry);

        if now < due {
            prop_assert_eq!(front.lookup(&key, now), Lookup::Fresh(value));
            prop_assert_eq!(front.in_flight(), 0);
        }

        if due < expiry {
            prop_assert_eq!(
                front.lookup(&key, due),
                Lookup::Fetch { serve: Some(value) }
            );
            match front.lookup(&key, due) {
                Lookup::Wait { serve, .. } => prop_assert_eq!(serve, Some(value)),
                other => {
                    return Err(TestCaseError::fail(format!(
                        "expected Lookup::Wait with served binding, got {other:?}"
                    )));
                }
            }
        }
    }

    #[test]
    fn max_bindings_cap_is_never_exceeded_with_one_floor(
        requester in any::<[u8; 32]>(),
        max_bindings in 0usize..=8,
        keys in prop::collection::btree_set(any::<[u8; 32]>(), 1..=20),
    ) {
        let cap = max_bindings.max(1);
        let mut front = ResolverFront::new(requester, max_bindings);
        let total = keys.len();

        for (step, key) in keys.into_iter().enumerate() {
            let now = u64::try_from(step).unwrap_or(u64::MAX).saturating_mul(1_000);
            let _ = front.lookup(&key, now);
            let _ = front.complete(
                &key,
                Fetched::Found {
                    value: now,
                    ttl_ms: 60_000,
                },
                now,
            );
            prop_assert!(front.bindings() <= cap);
        }

        prop_assert_eq!(front.bindings(), total.min(cap));
    }

    #[test]
    fn not_found_caches_absence_and_unavailable_respects_staleness(
        requester in any::<[u8; 32]>(),
        key_absent in any::<[u8; 32]>(),
        key_held in any::<[u8; 32]>(),
        now in 0u64..=1_000_000_000u64,
        ttl_ms in 10_000u64..=600_000u64,
        value in any::<u64>(),
    ) {
        prop_assume!(key_absent != key_held);
        let mut front = ResolverFront::new(requester, 8);

        let _ = front.lookup(&key_absent, now);
        let unknown = front.complete(&key_absent, Fetched::Unavailable, now);
        prop_assert_eq!(&unknown.answer, &Answer::Unknown);
        prop_assert!(!is_current(&unknown.answer));

        let _ = front.lookup(&key_absent, now);
        let not_found = front.complete(&key_absent, Fetched::NotFound { ttl_ms }, now);
        prop_assert_eq!(&not_found.answer, &Answer::NotFound);
        prop_assert!(is_current(&not_found.answer));
        prop_assert_eq!(front.lookup(&key_absent, now), Lookup::Absent);

        let _ = front.lookup(&key_held, now);
        let _ = front.complete(&key_held, Fetched::Found { value, ttl_ms }, now);

        let within_lease = front.complete(&key_held, Fetched::Unavailable, now.saturating_add(1));
        prop_assert!(matches!(within_lease.answer, Answer::Offline(_)));
        prop_assert!(is_current(&within_lease.answer));

        let after_expiry = front.complete(
            &key_held,
            Fetched::Unavailable,
            now.saturating_add(ttl_ms).saturating_add(1),
        );
        prop_assert!(matches!(after_expiry.answer, Answer::Offline(_)));
        prop_assert!(!is_current(&after_expiry.answer));
    }
}

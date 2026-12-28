//! Property-based tests for `id_sync::namespace_front` (Crate Audit 1A, Run 2024).
//!
//! Covers name-key determinism, bounded oldest-verified eviction, singleflight
//! coalescing, refresh-ahead serving, negative-cache interaction, offline
//! staleness badges, and `u64::MAX` saturating timestamp boundaries.

use id_sync::namespace_front::{
    Answer, Fetched, Lookup, ResolverFront, is_current, name_key,
};
use id_sync::namespace_refresh::{OfflineAnswer, Staleness};
use proptest::prelude::*;

proptest! {
    #[test]
    fn name_key_is_deterministic_and_distinct_for_distinct_inputs(
        a in prop::collection::vec(any::<u8>(), 0..96),
        b in prop::collection::vec(any::<u8>(), 0..96),
    ) {
        prop_assert_eq!(name_key(&a), name_key(&a));
        if a != b {
            prop_assert_ne!(name_key(&a), name_key(&b));
        }
    }

    #[test]
    fn capacity_is_enforced_with_floor_of_one(
        requester in any::<[u8; 32]>(),
        max_bindings in 0usize..12,
        names in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..24), 1..30),
        base_now in 0u64..10_000_000,
        ttl_ms in 1_000u64..600_000,
    ) {
        let mut front: ResolverFront<u32> = ResolverFront::new(requester, max_bindings);
        let cap = max_bindings.max(1);
        for (idx, raw) in names.iter().enumerate() {
            let key = name_key(raw);
            let now = base_now.saturating_add(u64::try_from(idx).unwrap_or(0).saturating_mul(10));
            let _ = front.lookup(&key, now);
            let val = u32::try_from(idx).unwrap_or(u32::MAX);
            let _ = front.complete(&key, Fetched::Found { value: val, ttl_ms }, now);
            prop_assert!(front.bindings() <= cap);
            prop_assert_eq!(front.in_flight(), 0);
        }
    }

    #[test]
    fn singleflight_coalesces_waiters_and_drains_in_arrival_order(
        requester in any::<[u8; 32]>(),
        name in prop::collection::vec(any::<u8>(), 1..48),
        extra_waiters in 1usize..16,
        now in 1_000u64..10_000_000,
        value in any::<u64>(),
        ttl_ms in 10_000u64..600_000,
    ) {
        let mut front: ResolverFront<u64> = ResolverFront::new(requester, 16);
        let key = name_key(&name);

        prop_assert_eq!(front.lookup(&key, now), Lookup::Fetch { serve: None });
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
                        "expected Lookup::Wait, got {other:?}"
                    )));
                }
            }
        }

        let completion = front.complete(&key, Fetched::Found { value, ttl_ms }, now);
        prop_assert_eq!(&completion.answer, &Answer::Found(value));
        prop_assert!(is_current(&completion.answer));
        prop_assert_eq!(completion.waiters, expected_waiters);
        prop_assert_eq!(front.in_flight(), 0);
    }

    #[test]
    fn refresh_ahead_serves_current_binding_before_expiry(
        requester in any::<[u8; 32]>(),
        name in prop::collection::vec(any::<u8>(), 1..48),
        verified_at in 0u64..100_000_000,
        ttl_ms in 1_000u64..1_000_000,
        value in any::<u32>(),
    ) {
        let mut front: ResolverFront<u32> = ResolverFront::new(requester, 8);
        let key = name_key(&name);
        let _ = front.lookup(&key, verified_at);
        let _ = front.complete(&key, Fetched::Found { value, ttl_ms }, verified_at);

        let Some(due) = front.refresh_due(&key) else {
            return Err(TestCaseError::fail("expected refresh_due to be Some"));
        };
        let expiry = verified_at.saturating_add(ttl_ms);
        prop_assert!(due >= verified_at);
        prop_assert!(due < expiry);

        if due > verified_at {
            prop_assert_eq!(front.lookup(&key, due - 1), Lookup::Fresh(value));
        }

        // At refresh_due (still strictly before expiry), leader fetches while serving current value.
        prop_assert_eq!(front.lookup(&key, due), Lookup::Fetch { serve: Some(value) });
        match front.lookup(&key, due) {
            Lookup::Wait { serve, .. } => prop_assert_eq!(serve, Some(value)),
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected Lookup::Wait with serve=Some, got {other:?}"
                )));
            }
        }
    }

    #[test]
    fn negative_cache_serves_absent_until_ttl_then_recovers_on_found(
        requester in any::<[u8; 32]>(),
        name in prop::collection::vec(any::<u8>(), 1..48),
        base_sec in 10u64..1_000_000,
        neg_ttl_secs in 2u64..120,
        value in any::<u32>(),
    ) {
        let mut front: ResolverFront<u32> = ResolverFront::new(requester, 8);
        let key = name_key(&name);
        let now = base_sec.saturating_mul(1000);
        let neg_ttl_ms = neg_ttl_secs.saturating_mul(1000);

        prop_assert_eq!(front.lookup(&key, now), Lookup::Fetch { serve: None });
        let comp = front.complete(&key, Fetched::NotFound { ttl_ms: neg_ttl_ms }, now);
        prop_assert_eq!(&comp.answer, &Answer::NotFound);
        prop_assert!(is_current(&comp.answer));

        // Immediately after negative caching, lookup must return Absent.
        prop_assert_eq!(front.lookup(&key, now), Lookup::Absent);

        // Past negative TTL, lookup must trigger a fresh fetch.
        let after = now.saturating_add(neg_ttl_ms).saturating_add(2_000);
        prop_assert_eq!(front.lookup(&key, after), Lookup::Fetch { serve: None });
        let found = front.complete(&key, Fetched::Found { value, ttl_ms: 60_000 }, after);
        prop_assert_eq!(found.answer, Answer::Found(value));
        prop_assert_eq!(front.lookup(&key, after), Lookup::Fresh(value));
    }

    #[test]
    fn offline_unavailable_badges_within_lease_vs_stale_and_handles_u64_max(
        requester in any::<[u8; 32]>(),
        name in prop::collection::vec(any::<u8>(), 1..48),
        verified_at in 0u64..100_000_000,
        ttl_ms in 100u64..100_000,
        value in any::<u32>(),
    ) {
        let mut front: ResolverFront<u32> = ResolverFront::new(requester, 4);
        let key = name_key(&name);

        // Uncached unavailable -> Unknown (not current).
        let _ = front.lookup(&key, verified_at);
        let unknown = front.complete(&key, Fetched::Unavailable, verified_at);
        prop_assert_eq!(&unknown.answer, &Answer::Unknown);
        prop_assert!(!is_current(&unknown.answer));

        // Populate verified binding.
        let _ = front.lookup(&key, verified_at);
        let _ = front.complete(&key, Fetched::Found { value, ttl_ms }, verified_at);

        // Unavailable within lease -> Offline(WithinLease) and is_current == true.
        let within_t = verified_at.saturating_add(ttl_ms / 2);
        let within_comp = front.complete(&key, Fetched::Unavailable, within_t);
        prop_assert_eq!(
            &within_comp.answer,
            &Answer::Offline(OfflineAnswer {
                value,
                staleness: Staleness::WithinLease {
                    age_ms: within_t.saturating_sub(verified_at),
                },
            })
        );
        prop_assert!(is_current(&within_comp.answer));

        // Unavailable past lease -> Offline(Stale) and is_current == false.
        let stale_t = verified_at.saturating_add(ttl_ms).saturating_add(1);
        let stale_comp = front.complete(&key, Fetched::Unavailable, stale_t);
        prop_assert_eq!(
            &stale_comp.answer,
            &Answer::Offline(OfflineAnswer {
                value,
                staleness: Staleness::Stale {
                    age_ms: stale_t.saturating_sub(verified_at),
                },
            })
        );
        prop_assert!(!is_current(&stale_comp.answer));

        // Extreme timestamp u64::MAX must never panic or overflow.
        let max_comp = front.complete(&key, Fetched::Unavailable, u64::MAX);
        prop_assert!(!is_current(&max_comp.answer));
    }
}

//! Property-based audit suite for `id_sync::namespace_front` (#4406, #25105).
//!
//! Covers:
//! - Deterministic BLAKE3 `name_key` derivation
//! - Singleflight herd coalescing and arrival-order waiter delivery
//! - Refresh-ahead window serving current bindings and within-lease outage badges
//! - Post-expiry outage staleness badges and `is_current` classification
//! - Negative-cache `Absent` windows, binding override, and miss replacement
//! - Bounded binding capacity (`max_bindings` clamped to >= 1) with oldest-first eviction

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_sync::namespace_front::{
    Answer, Fetched, Lookup, ResolverFront, is_current, name_key,
};
use id_sync::namespace_refresh::{OfflineAnswer, Staleness, refresh_at};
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
    fn singleflight_herd_coalesces_waiters_in_arrival_order(
        requester in any::<[u8; 32]>(),
        raw_name in prop::collection::vec(any::<u8>(), 1..32),
        waiter_count in 0u64..32,
        value in any::<u64>(),
        ttl_ms in 10u64..=1_000_000,
        t0 in 0u64..1_000_000,
    ) {
        let mut front: ResolverFront<u64> = ResolverFront::new(requester, 16);
        let key = name_key(&raw_name);

        prop_assert_eq!(front.lookup(&key, t0), Lookup::Fetch { serve: None });
        prop_assert_eq!(front.in_flight(), 1);

        let mut waiters = Vec::new();
        for step in 0..waiter_count {
            let now = t0.saturating_add(step);
            match front.lookup(&key, now) {
                Lookup::Wait { waiter, serve } => {
                    prop_assert_eq!(serve, None);
                    if let Some(&prev) = waiters.last() {
                        prop_assert!(waiter > prev);
                    }
                    waiters.push(waiter);
                }
                other => {
                    return Err(TestCaseError::fail(format!(
                        "expected Lookup::Wait during in-flight fetch, got {other:?}"
                    )));
                }
            }
        }
        prop_assert_eq!(front.in_flight(), 1);

        let done = front.complete(&key, Fetched::Found { value, ttl_ms }, t0);
        prop_assert_eq!(&done.answer, &Answer::Found(value));
        prop_assert!(is_current(&done.answer));
        prop_assert_eq!(done.waiters, waiters);
        prop_assert_eq!(front.in_flight(), 0);
        prop_assert_eq!(front.bindings(), 1);
    }

    #[test]
    fn refresh_ahead_serves_binding_and_outage_remains_within_lease(
        requester in any::<[u8; 32]>(),
        raw_name in prop::collection::vec(any::<u8>(), 1..32),
        value in any::<u32>(),
        ttl_ms in 100u64..=1_000_000,
        t0 in 0u64..1_000_000,
    ) {
        let mut front: ResolverFront<u32> = ResolverFront::new(requester, 8);
        let key = name_key(&raw_name);

        let _ = front.lookup(&key, t0);
        let _ = front.complete(&key, Fetched::Found { value, ttl_ms }, t0);

        let expected_due = refresh_at(t0, ttl_ms, &requester, &key);
        prop_assert_eq!(front.refresh_due(&key), Some(expected_due));
        prop_assert!(expected_due >= t0);
        prop_assert!(expected_due < t0.saturating_add(ttl_ms));

        if expected_due > t0 {
            prop_assert_eq!(front.lookup(&key, expected_due - 1), Lookup::Fresh(value));
        }

        prop_assert_eq!(
            front.lookup(&key, expected_due),
            Lookup::Fetch { serve: Some(value) }
        );
        let waiter_id = match front.lookup(&key, expected_due) {
            Lookup::Wait { waiter, serve } => {
                prop_assert_eq!(serve, Some(value));
                waiter
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected Lookup::Wait during refresh-ahead, got {other:?}"
                )));
            }
        };

        let done = front.complete(&key, Fetched::Unavailable, expected_due);
        prop_assert_eq!(done.waiters, vec![waiter_id]);
        prop_assert_eq!(
            &done.answer,
            &Answer::Offline(OfflineAnswer {
                value,
                staleness: Staleness::WithinLease {
                    age_ms: expected_due.saturating_sub(t0),
                },
            })
        );
        prop_assert!(is_current(&done.answer));
    }

    #[test]
    fn post_expiry_outage_serves_stale_and_uncached_outage_is_unknown(
        requester in any::<[u8; 32]>(),
        raw_name in prop::collection::vec(any::<u8>(), 1..32),
        value in any::<u32>(),
        ttl_ms in 10u64..=1_000_000,
        t0 in 0u64..1_000_000,
        extra_ms in 0u64..=100_000,
    ) {
        let mut front: ResolverFront<u32> = ResolverFront::new(requester, 8);
        let key = name_key(&raw_name);

        let _ = front.lookup(&key, t0);
        let _ = front.complete(&key, Fetched::Found { value, ttl_ms }, t0);

        let expired_now = t0.saturating_add(ttl_ms).saturating_add(extra_ms);
        prop_assert_eq!(front.lookup(&key, expired_now), Lookup::Fetch { serve: None });
        let done = front.complete(&key, Fetched::Unavailable, expired_now);
        prop_assert_eq!(
            &done.answer,
            &Answer::Offline(OfflineAnswer {
                value,
                staleness: Staleness::Stale {
                    age_ms: ttl_ms.saturating_add(extra_ms),
                },
            })
        );
        prop_assert!(!is_current(&done.answer));

        let uncached = name_key(b"never-verified.example");
        if uncached != key {
            prop_assert_eq!(front.lookup(&uncached, expired_now), Lookup::Fetch { serve: None });
            let unknown = front.complete(&uncached, Fetched::Unavailable, expired_now);
            prop_assert_eq!(&unknown.answer, &Answer::Unknown);
            prop_assert!(!is_current(&unknown.answer));
        }
    }

    #[test]
    fn negative_cache_absent_window_and_binding_transitions(
        requester in any::<[u8; 32]>(),
        raw_name in prop::collection::vec(any::<u8>(), 1..32),
        t0_secs in 0u64..100_000,
        ttl_secs in 1u64..=60,
        probe_fraction in 0u64..1000,
        value in any::<u32>(),
    ) {
        let mut front: ResolverFront<u32> = ResolverFront::new(requester, 8);
        let key = name_key(&raw_name);
        let t0 = t0_secs.saturating_mul(1000);
        let ttl_ms = ttl_secs.saturating_mul(1000);

        let _ = front.lookup(&key, t0);
        let missed = front.complete(&key, Fetched::NotFound { ttl_ms }, t0);
        prop_assert_eq!(&missed.answer, &Answer::NotFound);
        prop_assert!(is_current(&missed.answer));

        let offset = (ttl_ms.saturating_sub(1)).min(probe_fraction.saturating_mul(ttl_secs));
        prop_assert_eq!(front.lookup(&key, t0.saturating_add(offset)), Lookup::Absent);
        prop_assert_eq!(
            front.lookup(&key, t0.saturating_add(ttl_ms)),
            Lookup::Fetch { serve: None }
        );

        // A Found completion clears the negative entry and restores freshness.
        let found_at = t0.saturating_add(ttl_ms);
        let found = front.complete(
            &key,
            Fetched::Found {
                value,
                ttl_ms: 60_000,
            },
            found_at,
        );
        prop_assert_eq!(&found.answer, &Answer::Found(value));
        prop_assert_eq!(front.lookup(&key, found_at), Lookup::Fresh(value));

        // A subsequent NotFound removes the verified binding and returns Absent.
        let miss_at = found_at.saturating_add(1_000);
        let _ = front.complete(&key, Fetched::NotFound { ttl_ms: 10_000 }, miss_at);
        prop_assert_eq!(front.bindings(), 0);
        prop_assert_eq!(front.refresh_due(&key), None);
        prop_assert_eq!(front.lookup(&key, miss_at.saturating_add(500)), Lookup::Absent);
    }

    #[test]
    fn bounded_capacity_clamps_zero_to_one_and_evicts_oldest_verified_first(
        requester in any::<[u8; 32]>(),
        max_bindings in 0usize..=8,
        insert_count in 1usize..=20,
    ) {
        let mut front: ResolverFront<usize> = ResolverFront::new(requester, max_bindings);
        let effective_cap = max_bindings.max(1);
        let keys: Vec<[u8; 32]> = (0..insert_count)
            .map(|idx| name_key(format!("host-{idx}.example").as_bytes()))
            .collect();

        for (step, (idx, key)) in (0u64..).zip(keys.iter().enumerate()) {
            let now = step.saturating_mul(10);
            let _ = front.lookup(key, now);
            let _ = front.complete(
                key,
                Fetched::Found {
                    value: idx,
                    ttl_ms: 60_000,
                },
                now,
            );
            prop_assert!(front.bindings() <= effective_cap);
        }

        let expected_kept = insert_count.min(effective_cap);
        prop_assert_eq!(front.bindings(), expected_kept);
        let cutoff = insert_count.saturating_sub(expected_kept);
        for (idx, key) in keys.iter().enumerate() {
            if idx < cutoff {
                prop_assert_eq!(front.refresh_due(key), None);
            } else {
                prop_assert!(front.refresh_due(key).is_some());
            }
        }
    }
}

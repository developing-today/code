//! Cross-module property-based tests for the `id-sync` herd-proof namespace
//! resolver front, jittered refresh, singleflight coalescing, offline staleness
//! badges, and negative-cache integration (`namespace_front`,
//! `namespace_refresh`, and `negative_cache`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::namespace_front::{
    Answer, Fetched, Lookup, ResolverFront, is_current, name_key,
};
use id_sync::namespace_refresh::{
    JITTER_PER_MILLE, REFRESH_CENTRE_PER_MILLE, Staleness, refresh_at,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_refresh_at_jitter_window_and_determinism(
        granted_at in 0u64..=10_000_000_000u64,
        ttl_ms in 2u64..=86_400_000u64,
        requester in any::<[u8; 32]>(),
        name in prop::collection::vec(any::<u8>(), 0..=48),
    ) {
        let r1 = refresh_at(granted_at, ttl_ms, &requester, &name);
        let r2 = refresh_at(granted_at, ttl_ms, &requester, &name);
        prop_assert_eq!(r1, r2);

        // Strictly before expiry for ttl_ms >= 2, and never before granted_at.
        prop_assert!(r1 >= granted_at);
        prop_assert!(r1 < granted_at.saturating_add(ttl_ms));

        let centre = u128::from(ttl_ms) * u128::from(REFRESH_CENTRE_PER_MILLE) / 1000;
        let spread = centre * u128::from(JITTER_PER_MILLE) / 1000;
        let min_delay = u64::try_from(centre.saturating_sub(spread)).unwrap_or(u64::MAX);
        let max_delay = u64::try_from((centre + spread).min(u128::from(ttl_ms - 1))).unwrap_or(u64::MAX);

        let delay = r1.saturating_sub(granted_at);
        prop_assert!(delay >= min_delay);
        prop_assert!(delay <= max_delay);
    }

    #[test]
    fn prop_resolver_front_singleflight_coalescing_and_refresh_ahead(
        requester in any::<[u8; 32]>(),
        name in prop::collection::vec(any::<u8>(), 1..=32),
        waiter_count in 1usize..=8usize,
        ttl_ms in 10_000u64..=600_000u64,
        value in 1u64..=10_000u64,
    ) {
        let key = name_key(&name);
        let mut front: ResolverFront<u64> = ResolverFront::new(requester, 16);
        let t0 = 1_000_000u64;

        // First lookup leads; subsequent lookups coalesce as Wait in arrival order.
        prop_assert_eq!(front.lookup(&key, t0), Lookup::Fetch { serve: None });
        prop_assert_eq!(front.in_flight(), 1);

        let mut expected_waiters = Vec::with_capacity(waiter_count);
        for _ in 0..waiter_count {
            match front.lookup(&key, t0) {
                Lookup::Wait { waiter, serve } => {
                    prop_assert_eq!(serve, None);
                    expected_waiters.push(waiter);
                }
                other => return Err(TestCaseError::fail(format!("expected Wait, got {other:?}"))),
            }
        }

        let completion = front.complete(&key, Fetched::Found { value, ttl_ms }, t0);
        prop_assert!(is_current(&completion.answer));
        prop_assert_eq!(completion.answer, Answer::Found(value));
        prop_assert_eq!(completion.waiters, expected_waiters);
        prop_assert_eq!(front.in_flight(), 0);
        prop_assert_eq!(front.bindings(), 1);

        let due = front.refresh_due(&key).expect("refresh_due present after Found");
        prop_assert!(due > t0);
        prop_assert!(due < t0 + ttl_ms);

        // Before refresh_due, lookup returns Fresh without starting a flight.
        prop_assert_eq!(front.lookup(&key, due - 1), Lookup::Fresh(value));
        prop_assert_eq!(front.in_flight(), 0);

        // At refresh_due (still within lease), lookup starts refresh-ahead while serving current binding.
        prop_assert_eq!(front.lookup(&key, due), Lookup::Fetch { serve: Some(value) });
        prop_assert_eq!(front.in_flight(), 1);

        // A second lookup during refresh-ahead waits and still gets serve: Some(value).
        match front.lookup(&key, due) {
            Lookup::Wait { serve, .. } => prop_assert_eq!(serve, Some(value)),
            other => return Err(TestCaseError::fail(format!("expected Wait with serve, got {other:?}"))),
        }
    }

    #[test]
    fn prop_resolver_front_not_found_and_offline_staleness(
        requester in any::<[u8; 32]>(),
        name in prop::collection::vec(any::<u8>(), 1..=24),
        neg_ttl_secs in 2u64..=120u64,
        pos_ttl_ms in 5_000u64..=120_000u64,
        val in 1u32..=999u32,
    ) {
        let key = name_key(&name);
        let mut front: ResolverFront<u32> = ResolverFront::new(requester, 8);
        let t0 = 5_000_000u64;

        // Unknown when unavailable before anything was verified.
        prop_assert_eq!(front.lookup(&key, t0), Lookup::Fetch { serve: None });
        let unknown = front.complete(&key, Fetched::Unavailable, t0);
        prop_assert!(!is_current(&unknown.answer));
        prop_assert_eq!(unknown.answer, Answer::Unknown);

        // NotFound populates the negative cache for neg_ttl_secs.
        prop_assert_eq!(front.lookup(&key, t0), Lookup::Fetch { serve: None });
        let neg_ttl_ms = neg_ttl_secs * 1_000;
        let nf = front.complete(&key, Fetched::NotFound { ttl_ms: neg_ttl_ms }, t0);
        prop_assert!(is_current(&nf.answer));
        prop_assert_eq!(nf.answer, Answer::NotFound);

        prop_assert_eq!(front.lookup(&key, t0 + 500), Lookup::Absent);
        // After negative lease expires, lookup resumes fetching.
        let after_neg = t0 + neg_ttl_ms + 1_000;
        prop_assert_eq!(front.lookup(&key, after_neg), Lookup::Fetch { serve: None });

        // Populate verified binding, then simulate upstream unavailable both within lease and stale.
        let found = front.complete(&key, Fetched::Found { value: val, ttl_ms: pos_ttl_ms }, after_neg);
        prop_assert_eq!(found.answer, Answer::Found(val));

        let due = front.refresh_due(&key).expect("due present");
        let _ = front.lookup(&key, due);
        let offline_within = front.complete(&key, Fetched::Unavailable, due);
        match &offline_within.answer {
            Answer::Offline(off) => {
                prop_assert_eq!(off.value, val);
                prop_assert_eq!(off.staleness, Staleness::WithinLease { age_ms: due - after_neg });
                prop_assert!(is_current(&offline_within.answer));
            }
            other => return Err(TestCaseError::fail(format!("expected Offline WithinLease, got {other:?}"))),
        }

        let past_expiry = after_neg + pos_ttl_ms + 100;
        prop_assert_eq!(front.lookup(&key, past_expiry), Lookup::Fetch { serve: None });
        let offline_stale = front.complete(&key, Fetched::Unavailable, past_expiry);
        match &offline_stale.answer {
            Answer::Offline(off) => {
                prop_assert_eq!(off.value, val);
                prop_assert_eq!(off.staleness, Staleness::Stale { age_ms: past_expiry - after_neg });
                prop_assert!(!is_current(&offline_stale.answer));
            }
            other => return Err(TestCaseError::fail(format!("expected Offline Stale, got {other:?}"))),
        }
    }

    #[test]
    fn prop_resolver_front_eviction_bounds_capacity_oldest_first(
        requester in any::<[u8; 32]>(),
        max_bindings in 1usize..=6usize,
        insert_count in 1usize..=16usize,
    ) {
        let mut front: ResolverFront<usize> = ResolverFront::new(requester, max_bindings);
        let ttl_ms = 600_000u64;

        for idx in 0..insert_count {
            let key = name_key(&idx.to_be_bytes());
            let now = 10_000u64 + (idx as u64) * 100;
            let _ = front.lookup(&key, now);
            let _ = front.complete(&key, Fetched::Found { value: idx, ttl_ms }, now);
            prop_assert!(front.bindings() <= max_bindings);
        }

        let expected_len = insert_count.min(max_bindings);
        prop_assert_eq!(front.bindings(), expected_len);

        // The most recently inserted `expected_len` keys remain cached.
        let keep_start = insert_count - expected_len;
        for idx in keep_start..insert_count {
            let key = name_key(&idx.to_be_bytes());
            prop_assert!(front.refresh_due(&key).is_some());
        }
        for idx in 0..keep_start {
            let key = name_key(&idx.to_be_bytes());
            prop_assert!(front.refresh_due(&key).is_none());
        }
    }
}

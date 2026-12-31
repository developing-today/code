//! Property-based integration tests for the `serving_limits` + `receive_budget`
//! + `negative_cache` fetch-paging, rate/aggregate limiting, headroom accounting,
//! and bounded negative-resolution caching pipeline.
//!
//! ABI drift-audit scope (Run 232, 2026-12-31T21:27:00Z):
//! Audited against `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`, and
//! `pkgs/id/examples/roc-stdio/platform.roc` at `dc2c39c7fa02`.
//! This file is a pure Rust `id-sync` serving-limits, receive-budget, and negative-cache pipeline property-based test suite with no FFI exports,
//! host shims, or Roc platform bindings; zero ABI drift found (Refs #20792, Refs #20785).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::revocation_freshness::FreshnessRefusal;
use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};
use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};
use id_sync::serving_limits::{
    OwnerAggregateLimits, RATE_WINDOW_MS, ServingGate, ServingRefusal, ShareServingLimits,
    plan_fetch,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn serving_limits_effective_clamps_to_platform_ceilings(
        owner_objs in 1u64..50_000,
        owner_bytes in 1u64..500_000_000,
        owner_rpm in 1u32..500,
        ceil_objs in 1u64..50_000,
        ceil_bytes in 1u64..500_000_000,
        ceil_rpm in 1u32..500,
    ) {
        let owner = ShareServingLimits {
            max_objects_per_fetch: owner_objs,
            max_bytes_per_fetch: owner_bytes,
            max_requests_per_minute: owner_rpm,
        };
        let ceil = ShareServingLimits {
            max_objects_per_fetch: ceil_objs,
            max_bytes_per_fetch: ceil_bytes,
            max_requests_per_minute: ceil_rpm,
        };
        let eff = ShareServingLimits::effective(Some(&owner), &ceil);
        prop_assert_eq!(eff.max_objects_per_fetch, owner_objs.min(ceil_objs));
        prop_assert_eq!(eff.max_bytes_per_fetch, owner_bytes.min(ceil_bytes));
        prop_assert_eq!(eff.max_requests_per_minute, owner_rpm.min(ceil_rpm));
        prop_assert!(eff.validate().is_ok());
    }

    #[test]
    fn plan_fetch_pages_partition_snapshot_exactly_and_couple_with_receive_budget(
        object_sizes in prop::collection::vec(1u64..500, 1..40),
        max_objects in 1u64..10,
        max_bytes in 50u64..1200,
    ) {
        let limits = ShareServingLimits {
            max_objects_per_fetch: max_objects,
            max_bytes_per_fetch: max_bytes,
            max_requests_per_minute: 60,
        };

        let mut cursor = 0u64;
        let mut total_objects = 0u64;
        let mut total_bytes = 0u64;
        let mut pages = Vec::new();

        loop {
            let page = plan_fetch(&object_sizes, cursor, &limits);
            prop_assert_eq!(page.start, cursor);
            prop_assert!(page.objects >= 1);
            prop_assert!(page.objects <= max_objects);
            // Atomic oversized object may exceed max_bytes only when served alone.
            if page.objects > 1 {
                prop_assert!(page.bytes <= max_bytes);
            }
            total_objects = total_objects.saturating_add(page.objects);
            total_bytes = total_bytes.saturating_add(page.bytes);
            let next_cursor = page.resume_from;
            pages.push(page);
            match next_cursor {
                Some(next) => {
                    prop_assert_eq!(next, cursor + pages.last().unwrap().objects);
                    cursor = next;
                }
                None => break,
            }
        }

        let expected_bytes: u64 = object_sizes.iter().copied().sum();
        prop_assert_eq!(total_objects, object_sizes.len() as u64);
        prop_assert_eq!(total_bytes, expected_bytes);
        prop_assert!(pages.last().unwrap().is_complete());
        for p in &pages[..pages.len() - 1] {
            prop_assert!(p.is_capped());
        }

        // Feed pages into a ReceiveBudget sized for half the total, verifying pause & replenish.
        let mut budget = ReceiveBudget::new(total_objects / 2 + 1, total_bytes / 2 + 1);
        let mut metrics = ReceiveHeadroomMetrics::new();
        let mut accepted_objs = 0u64;
        let mut accepted_bytes = 0u64;

        for page in &pages {
            if let Err(pause) = budget.accept_recorded(page.objects, page.bytes, &mut metrics) {
                prop_assert!(matches!(pause, ReceivePause::ObjectLimit | ReceivePause::ByteLimit));
                budget.replenish(page.objects, page.bytes);
                prop_assert!(budget.accept_recorded(page.objects, page.bytes, &mut metrics).is_ok());
            }
            accepted_objs = accepted_objs.saturating_add(page.objects);
            accepted_bytes = accepted_bytes.saturating_add(page.bytes);
        }
        prop_assert_eq!(accepted_objs, total_objects);
        prop_assert_eq!(accepted_bytes, total_bytes);

        // Freshness refusals increment independent counters in ReceiveHeadroomMetrics.
        metrics.record_freshness_refusal(&FreshnessRefusal::NeverConfirmed);
        prop_assert_eq!(metrics.total_freshness_refusals(), 1);
        prop_assert!(metrics.has_refusals());
    }

    #[test]
    fn serving_gate_enforces_rate_aggregate_and_concurrency_caps(
        obj_size in 10u64..100,
        now_ms in 1_000u64..100_000,
    ) {
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 4,
            max_bytes_per_window: obj_size * 4,
            window_ms: RATE_WINDOW_MS,
            max_concurrent_fetches: 1,
        };
        let share_limits = ShareServingLimits {
            max_objects_per_fetch: 2,
            max_bytes_per_fetch: obj_size * 2,
            max_requests_per_minute: 2,
        };
        let sizes = vec![obj_size; 6];
        let mut gate = ServingGate::new(owner_limits);

        // Concurrency cap: 1 allowed, 2nd refused until end_owner_fetch.
        prop_assert_eq!(gate.begin_owner_fetch("owner-1"), Ok(()));
        prop_assert_eq!(
            gate.begin_owner_fetch("owner-1"),
            Err(ServingRefusal::OwnerConcurrencyExceeded)
        );
        prop_assert_eq!(gate.owner_in_flight_count("owner-1"), 1);
        gate.end_owner_fetch("owner-1");
        prop_assert_eq!(gate.owner_in_flight_count("owner-1"), 0);

        // Two fetches succeed for reader-1 (4 objects total = owner aggregate limit & reader RPM limit).
        let p1 = gate
            .serve_fetch("owner-1", "share-1", "reader-1", &sizes, 0, &share_limits, now_ms)
            .unwrap();
        prop_assert_eq!(p1.objects, 2);
        let p2 = gate
            .serve_fetch("owner-1", "share-1", "reader-1", &sizes, 2, &share_limits, now_ms + 1)
            .unwrap();
        prop_assert_eq!(p2.objects, 2);

        // Third fetch from reader-1 in same window is rate-limited.
        let rate_err = gate
            .serve_fetch("owner-1", "share-1", "reader-1", &sizes, 4, &share_limits, now_ms + 2)
            .unwrap_err();
        prop_assert!(rate_err.is_rate_limited());
        prop_assert!(rate_err.retry_after_ms().is_some());

        // Different reader-2 hits OwnerAggregateExceeded (owner already served 4 objects).
        let agg_err = gate
            .serve_fetch("owner-1", "share-1", "reader-2", &sizes, 0, &share_limits, now_ms + 2)
            .unwrap_err();
        prop_assert_eq!(agg_err, ServingRefusal::OwnerAggregateExceeded);

        // After the window elapses and pruning runs, serving succeeds again.
        let after = now_ms + RATE_WINDOW_MS + 1;
        gate.prune(after);
        prop_assert_eq!(gate.tracked_rate_windows(), 0);
        prop_assert_eq!(gate.tracked_owner_windows(), 0);
        prop_assert!(
            gate.serve_fetch("owner-1", "share-1", "reader-1", &sizes, 4, &share_limits, after)
                .is_ok()
        );
    }

    #[test]
    fn negative_cache_ttl_zero_ttl_pruning_and_budget_invariants(
        k1 in any::<[u8; 32]>(),
        k2 in any::<[u8; 32]>(),
        now in 100u64..10_000,
        ttl1 in 1u64..200,
        ttl2 in 201u64..500,
    ) {
        prop_assume!(k1 != k2);
        let mut cache = NegativeResolutionCache::new();
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);

        // Zero-TTL insert is never retained.
        cache.insert(k1, now, 0);
        prop_assert!(cache.is_empty());
        prop_assert!(!cache.contains(&k1, now));

        cache.insert(k1, now, ttl1);
        cache.insert(k2, now, ttl2);
        prop_assert_eq!(cache.entry_count(), 2);
        prop_assert!(cache.payload_bytes() > 0);
        prop_assert_eq!(
            cache.payload_bytes() + cache.remaining_budget_bytes(),
            cache.budget_bytes()
        );

        prop_assert!(cache.contains(&k1, now + ttl1 - 1));
        prop_assert!(cache.contains(&k2, now + ttl1));
        // k1 expired at now + ttl1, k2 still live.
        prop_assert!(!cache.contains(&k1, now + ttl1));
        prop_assert_eq!(cache.entry_count(), 1);

        // Pruning at now + ttl2 evicts k2.
        prop_assert_eq!(cache.prune_expired(now + ttl2), 1);
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.payload_bytes(), 0);

        cache.insert(k1, now, ttl1);
        cache.clear();
        prop_assert!(cache.is_empty());
    }
}

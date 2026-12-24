//! Cross-module property-based tests for `negative_cache`, `receive_budget`,
//! and `serving_limits`.
//!
//! Producer run: 20261222-220624 (model: Gemini, UTC: 2026-12-22T22:06:24Z,
//! seed: Gemini|2026-12-22T22:06:24Z|2026-12-22T16:06:24-06:00).

use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};
use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};
use id_sync::serving_limits::{
    FetchCap, LimitsError, OwnerAggregateLimits, RATE_WINDOW_MS, RateLimiter, ServingGate,
    ServingRefusal, ShareServingLimits, plan_fetch,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn negative_cache_ttl_boundary_zero_ttl_and_budget_bound(
        ops in prop::collection::vec((any::<[u8; 32]>(), 0u64..=10_000, 0u64..=500), 1..=64),
        probe_key in any::<[u8; 32]>(),
        now in 0u64..=1_000_000,
        ttl in 1u64..=10_000,
    ) {
        let mut cache = NegativeResolutionCache::new();
        prop_assert_eq!(cache.payload_bytes(), 0);

        // Zero-TTL insert is never retained.
        cache.insert(probe_key, now, 0);
        prop_assert!(!cache.contains(&probe_key, now));
        prop_assert_eq!(cache.payload_bytes(), 0);

        // Positive-TTL insert is live on [now, now + ttl) and expired at now + ttl.
        cache.insert(probe_key, now, ttl);
        let expires_at = now.saturating_add(ttl);
        prop_assert!(cache.contains(&probe_key, now));
        prop_assert!(cache.contains(&probe_key, expires_at - 1));
        prop_assert!(!cache.contains(&probe_key, expires_at));

        // Re-inserting with zero TTL actively evicts an existing live entry.
        cache.insert(probe_key, now, ttl);
        prop_assert!(cache.contains(&probe_key, now));
        cache.insert(probe_key, now, 0);
        prop_assert!(!cache.contains(&probe_key, now));

        // Arbitrary sequence never exceeds MAX_NEGATIVE_CACHE_BYTES.
        for (key, t, entry_ttl) in ops {
            cache.insert(key, t, entry_ttl);
            let _ = cache.contains(&key, t);
            prop_assert!(cache.payload_bytes() <= MAX_NEGATIVE_CACHE_BYTES);
        }
    }

    #[test]
    fn receive_budget_atomic_accept_and_headroom_metrics_consistency(
        max_objects in 0u64..=100,
        max_bytes in 0u64..=10_000,
        units in prop::collection::vec((0u64..=30, 0u64..=3_000), 0..=40),
    ) {
        let mut budget = ReceiveBudget::new(max_objects, max_bytes);
        let mut metrics = ReceiveHeadroomMetrics::new();
        let mut expected_obj_pauses = 0u64;
        let mut expected_byte_pauses = 0u64;

        for (objs, bytes) in units {
            let before_obj = budget.remaining_objects();
            let before_bytes = budget.remaining_bytes();
            let res = budget.accept_recorded(objs, bytes, &mut metrics);

            if objs > before_obj {
                prop_assert_eq!(res, Err(ReceivePause::ObjectLimit));
                prop_assert_eq!(budget.remaining_objects(), before_obj);
                prop_assert_eq!(budget.remaining_bytes(), before_bytes);
                expected_obj_pauses += 1;
            } else if bytes > before_bytes {
                prop_assert_eq!(res, Err(ReceivePause::ByteLimit));
                prop_assert_eq!(budget.remaining_objects(), before_obj);
                prop_assert_eq!(budget.remaining_bytes(), before_bytes);
                expected_byte_pauses += 1;
            } else {
                prop_assert_eq!(res, Ok(()));
                prop_assert_eq!(budget.remaining_objects(), before_obj - objs);
                prop_assert_eq!(budget.remaining_bytes(), before_bytes - bytes);
            }

            prop_assert_eq!(
                budget.is_exhausted(),
                budget.remaining_objects() == 0 || budget.remaining_bytes() == 0
            );
        }

        let snap = metrics.snapshot();
        prop_assert_eq!(snap.receive_pause_count(ReceivePause::ObjectLimit), expected_obj_pauses);
        prop_assert_eq!(snap.receive_pause_count(ReceivePause::ByteLimit), expected_byte_pauses);
        prop_assert_eq!(snap.total_pauses(), expected_obj_pauses + expected_byte_pauses);
        prop_assert_eq!(snap.total_freshness_refusals(), 0);
    }

    #[test]
    fn serving_limits_effective_clamping_validate_and_plan_fetch_exact_partition(
        owner_obj in 0u64..=50,
        owner_bytes in 0u64..=5_000,
        owner_rpm in 0u32..=120,
        ceil_obj in 1u64..=25,
        ceil_bytes in 1u64..=2_500,
        ceil_rpm in 1u32..=60,
        object_sizes in prop::collection::vec(0u64..=4_000, 0..=40),
    ) {
        let owner = ShareServingLimits {
            max_objects_per_fetch: owner_obj,
            max_bytes_per_fetch: owner_bytes,
            max_requests_per_minute: owner_rpm,
        };
        let ceil = ShareServingLimits {
            max_objects_per_fetch: ceil_obj,
            max_bytes_per_fetch: ceil_bytes,
            max_requests_per_minute: ceil_rpm,
        };

        // Validate reports the first zero field deterministically.
        match owner.validate() {
            Ok(()) => {
                prop_assert!(owner_obj > 0 && owner_bytes > 0 && owner_rpm > 0);
            }
            Err(LimitsError::Zero(field)) => {
                if owner_obj == 0 {
                    prop_assert_eq!(field, "max_objects_per_fetch");
                } else if owner_bytes == 0 {
                    prop_assert_eq!(field, "max_bytes_per_fetch");
                } else {
                    prop_assert_eq!(field, "max_requests_per_minute");
                }
            }
        }

        // Effective limits are always clamped to platform ceilings.
        let eff = ShareServingLimits::effective(Some(&owner), &ceil);
        prop_assert!(eff.max_objects_per_fetch <= ceil.max_objects_per_fetch);
        prop_assert!(eff.max_bytes_per_fetch <= ceil.max_bytes_per_fetch);
        prop_assert!(eff.max_requests_per_minute <= ceil.max_requests_per_minute);

        // Partition snapshot using positive limits (platform ceiling is guaranteed positive).
        prop_assert_eq!(ceil.validate(), Ok(()));
        let mut cursor = 0u64;
        let mut total_objects = 0u64;
        let mut total_bytes = 0u64;
        let mut pages = 0usize;

        loop {
            let page = plan_fetch(&object_sizes, cursor, &ceil);
            pages += 1;
            prop_assert!(pages <= object_sizes.len().max(1));
            prop_assert_eq!(page.start, cursor);
            prop_assert_eq!(page.capped_by.is_some(), page.resume_from.is_some());

            if page.objects > 1 {
                prop_assert!(page.objects <= ceil.max_objects_per_fetch);
                prop_assert!(page.bytes <= ceil.max_bytes_per_fetch);
            }
            if !object_sizes.is_empty() {
                prop_assert!(page.objects >= 1);
            }

            total_objects += page.objects;
            total_bytes = total_bytes.saturating_add(page.bytes);

            match (page.capped_by, page.resume_from) {
                (Some(cap), Some(next)) => {
                    prop_assert_eq!(next, cursor + page.objects);
                    prop_assert!(next < object_sizes.len() as u64);
                    // Verify named cap is consistent with wire vocabulary.
                    prop_assert!(matches!(cap, FetchCap::Objects | FetchCap::Bytes));
                    cursor = next;
                }
                (None, None) => break,
                _ => return Err(TestCaseError::fail("capped_by and resume_from diverged")),
            }
        }

        let expected_bytes = object_sizes
            .iter()
            .copied()
            .fold(0u64, u64::saturating_add);
        prop_assert_eq!(total_objects, object_sizes.len() as u64);
        prop_assert_eq!(total_bytes, expected_bytes);
    }

    #[test]
    fn serving_gate_aggregate_refusal_preserves_rate_slot_and_hands_off_to_receive_budget(
        object_sizes in prop::collection::vec(10u64..=200, 1..=12),
        rpm in 1u32..=6,
        max_concurrent in 1u32..=4,
        base_ms in 0u64..=100_000,
    ) {
        let share_limits = ShareServingLimits {
            max_objects_per_fetch: 3,
            max_bytes_per_fetch: 500,
            max_requests_per_minute: rpm,
        };
        let first_page = plan_fetch(&object_sizes, 0, &share_limits);

        // Set aggregate byte ceiling strictly below first_page.bytes so the first
        // serve_fetch fails with OwnerAggregateExceeded and must NOT consume a rate slot.
        let tight_owner_limits = OwnerAggregateLimits {
            max_objects_per_window: first_page.objects.max(1),
            max_bytes_per_window: first_page.bytes.saturating_sub(1),
            window_ms: RATE_WINDOW_MS,
            max_concurrent_fetches: max_concurrent,
        };
        if first_page.bytes > 1 {
            prop_assert_eq!(tight_owner_limits.validate(), Ok(()));
            let mut gate = ServingGate::new(tight_owner_limits);
            let res = gate.serve_fetch(
                "owner-1",
                "share-1",
                "reader-1",
                &object_sizes,
                0,
                &share_limits,
                base_ms,
            );
            prop_assert_eq!(res, Err(ServingRefusal::OwnerAggregateExceeded));

            // Now serve a 0-byte empty fetch in the same window: all `rpm` rate slots
            // must still be available because the aggregate refusal consumed none.
            for _ in 0..rpm {
                let ok_page = gate.serve_fetch(
                    "owner-1",
                    "share-1",
                    "reader-1",
                    &[],
                    0,
                    &share_limits,
                    base_ms,
                );
                prop_assert!(ok_page.is_ok());
            }
            // The (rpm + 1)th request in the same window is rate-limited.
            let limited = gate.serve_fetch(
                "owner-1",
                "share-1",
                "reader-1",
                &[],
                0,
                &share_limits,
                base_ms + 1,
            );
            prop_assert!(matches!(
                limited,
                Err(ServingRefusal::RateLimited { retry_after_ms }) if retry_after_ms == RATE_WINDOW_MS - 1
            ), "expected Err(RateLimited)");

            // Concurrency ceiling enforces max_concurrent and recovers on end_owner_fetch.
            for _ in 0..max_concurrent {
                prop_assert_eq!(gate.begin_owner_fetch("owner-1"), Ok(()));
            }
            prop_assert_eq!(
                gate.begin_owner_fetch("owner-1"),
                Err(ServingRefusal::OwnerConcurrencyExceeded)
            );
            gate.end_owner_fetch("owner-1");
            prop_assert_eq!(gate.begin_owner_fetch("owner-1"), Ok(()));
        }

        // Cross-module handoff: drain all served pages into a ReceiveBudget sized
        // exactly to the snapshot total; every page must be accepted and budget exhausted.
        let total_bytes: u64 = object_sizes.iter().copied().sum();
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: object_sizes.len() as u64 + 10,
            max_bytes_per_window: total_bytes + 10,
            window_ms: RATE_WINDOW_MS,
            max_concurrent_fetches: 4,
        };
        let mut gate = ServingGate::new(owner_limits);
        let mut reader_budget = ReceiveBudget::new(object_sizes.len() as u64, total_bytes);
        let mut metrics = ReceiveHeadroomMetrics::new();

        let mut cursor = 0u64;
        let mut t = base_ms;
        let mut served_in_window = 0u32;
        loop {
            if served_in_window >= rpm {
                t = t.saturating_add(RATE_WINDOW_MS);
                gate.prune(t);
                served_in_window = 0;
            }
            let page = match gate.serve_fetch(
                "owner-2",
                "share-2",
                "reader-2",
                &object_sizes,
                cursor,
                &share_limits,
                t,
            ) {
                Ok(p) => p,
                Err(err) => {
                    return Err(TestCaseError::fail(format!(
                        "unexpected serving refusal: {err:?}"
                    )));
                }
            };
            served_in_window += 1;
            prop_assert_eq!(
                reader_budget.accept_recorded(page.objects, page.bytes, &mut metrics),
                Ok(())
            );
            match page.resume_from {
                Some(next) => cursor = next,
                None => break,
            }
        }
        prop_assert_eq!(reader_budget.remaining_objects(), 0);
        prop_assert_eq!(reader_budget.remaining_bytes(), 0);
        prop_assert!(reader_budget.is_exhausted());
        prop_assert_eq!(metrics.total_pauses(), 0);

        // Standalone RateLimiter window rollover + prune equivalence.
        let mut rl = RateLimiter::new();
        for _ in 0..rpm {
            prop_assert_eq!(rl.check("s", "r", &share_limits, base_ms), Ok(()));
        }
        prop_assert!(matches!(
            rl.check("s", "r", &share_limits, base_ms),
            Err(ServingRefusal::RateLimited { .. })
        ), "expected Err(RateLimited)");
        rl.prune(base_ms + RATE_WINDOW_MS);
        prop_assert_eq!(
            rl.check("s", "r", &share_limits, base_ms + RATE_WINDOW_MS),
            Ok(())
        );
    }
}

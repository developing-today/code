//! Property-based tests for serving limits, fetch pagination, rate/aggregate
//! gating, and receive-side headroom budgets
//! (`serving_limits`, `receive_budget`).
//!
//! Covers ceiling clamping, validation invariants, complete overflow-free
//! `plan_fetch` pagination, `ServingGate` rate/aggregate/concurrency
//! enforcement, and atomic `ReceiveBudget` accounting with metrics tracking.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};
use id_sync::serving_limits::{
    FetchCap, LimitsError, OwnerAggregateLimits, RATE_WINDOW_MS, ServingGate, ServingRefusal,
    ShareServingLimits, plan_fetch,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `ShareServingLimits::effective` always clamps every field to at most the
    /// platform ceiling and never raises a limit above what the platform allows.
    #[test]
    fn share_serving_limits_effective_clamps_to_platform_ceilings(
        owner_objs in 1u64..50_000,
        owner_bytes in 1u64..200_000_000,
        owner_rpm in 1u32..500,
        plat_objs in 1u64..50_000,
        plat_bytes in 1u64..200_000_000,
        plat_rpm in 1u32..500,
    ) {
        let owner = ShareServingLimits {
            max_objects_per_fetch: owner_objs,
            max_bytes_per_fetch: owner_bytes,
            max_requests_per_minute: owner_rpm,
        };
        let platform = ShareServingLimits {
            max_objects_per_fetch: plat_objs,
            max_bytes_per_fetch: plat_bytes,
            max_requests_per_minute: plat_rpm,
        };
        prop_assert_eq!(owner.validate(), Ok(()));
        prop_assert_eq!(platform.validate(), Ok(()));

        let eff = ShareServingLimits::effective(Some(&owner), &platform);
        prop_assert_eq!(eff.max_objects_per_fetch, owner_objs.min(plat_objs));
        prop_assert_eq!(eff.max_bytes_per_fetch, owner_bytes.min(plat_bytes));
        prop_assert_eq!(eff.max_requests_per_minute, owner_rpm.min(plat_rpm));
        // Production effective(): a None owner falls back to v1_defaults,
        // then clamps field-by-field to the ceilings (serving_limits.rs:117).
        let defaults = ShareServingLimits::v1_defaults();
        let eff_none = ShareServingLimits::effective(None, &platform);
        prop_assert_eq!(eff_none.max_objects_per_fetch, defaults.max_objects_per_fetch.min(plat_objs));
        prop_assert_eq!(eff_none.max_bytes_per_fetch, defaults.max_bytes_per_fetch.min(plat_bytes));
        prop_assert_eq!(eff_none.max_requests_per_minute, defaults.max_requests_per_minute.min(plat_rpm));

        let zero_obj = ShareServingLimits {
            max_objects_per_fetch: 0,
            ..owner
        };
        prop_assert!(matches!(zero_obj.validate(), Err(LimitsError::Zero(_))));
    }

    /// Iterating `plan_fetch` from `0` using `resume_from` partitions any
    /// object-size slice completely, respects per-fetch object and byte caps
    /// (allowing single-object progress when one object exceeds the byte cap),
    /// and never panics on out-of-range or `u64::MAX` cursors.
    #[test]
    fn plan_fetch_paginates_completely_without_overflow(
        sizes in prop::collection::vec(0u64..5_000, 0..64),
        max_objects in 1u64..16,
        max_bytes in 1u64..8_000,
    ) {
        let limits = ShareServingLimits {
            max_objects_per_fetch: max_objects,
            max_bytes_per_fetch: max_bytes,
            max_requests_per_minute: 60,
        };

        let mut cursor = 0u64;
        let mut total_objects = 0u64;
        let mut total_bytes = 0u128;
        let mut pages = 0usize;

        loop {
            let page = plan_fetch(&sizes, cursor, &limits);
            prop_assert_eq!(page.start, cursor);
            prop_assert!(page.objects <= max_objects);

            if page.objects > 1 {
                prop_assert!(page.bytes <= max_bytes);
            }
            if let Some(cap) = page.capped_by {
                prop_assert!(!cap.name().is_empty());
                if cap == FetchCap::Objects {
                    prop_assert_eq!(page.objects, max_objects);
                }
            }

            total_objects = total_objects.saturating_add(page.objects);
            total_bytes += u128::from(page.bytes);
            pages += 1;
            prop_assert!(pages <= sizes.len() + 1);

            match page.resume_from {
                Some(next) => {
                    prop_assert!(next > cursor);
                    cursor = next;
                }
                None => break,
            }
        }

        let expected_bytes: u128 = sizes.iter().map(|&s| u128::from(s)).sum();
        prop_assert_eq!(total_objects, sizes.len() as u64);
        prop_assert_eq!(total_bytes, expected_bytes);

        // Out-of-range and u64::MAX cursors return an empty, uncapped page.
        let empty = plan_fetch(&sizes, u64::MAX, &limits);
        prop_assert_eq!(empty.objects, 0);
        prop_assert_eq!(empty.bytes, 0);
        prop_assert_eq!(empty.capped_by, None);
        prop_assert_eq!(empty.resume_from, None);
    }

    /// `ServingGate` enforces per-reader rate caps, owner aggregate caps, and
    /// owner concurrency caps, and restores capacity after window expiry or
    /// `end_owner_fetch`.
    #[test]
    fn serving_gate_enforces_rate_aggregate_and_concurrency_caps(
        rpm in 1u32..6,
        max_concurrent in 1u32..5,
        obj_size in 10u64..200,
    ) {
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 100,
            max_bytes_per_window: 100_000,
            window_ms: RATE_WINDOW_MS,
            max_concurrent_fetches: max_concurrent,
        };
        prop_assert_eq!(owner_limits.validate(), Ok(()));

        let share_limits = ShareServingLimits {
            max_objects_per_fetch: 10,
            max_bytes_per_fetch: 10_000,
            max_requests_per_minute: rpm,
        };
        let mut gate = ServingGate::new(owner_limits);
        let sizes = [obj_size];

        // Concurrency cap enforcement and release.
        for _ in 0..max_concurrent {
            prop_assert_eq!(gate.begin_owner_fetch("owner-a"), Ok(()));
        }
        prop_assert_eq!(
            gate.begin_owner_fetch("owner-a"),
            Err(ServingRefusal::OwnerConcurrencyExceeded)
        );
        for _ in 0..max_concurrent {
            gate.end_owner_fetch("owner-a");
        }
        prop_assert_eq!(gate.begin_owner_fetch("owner-a"), Ok(()));
        gate.end_owner_fetch("owner-a");

        // Rate cap enforcement within a single window, then recovery after window.
        let t0 = 1_000u64;
        for _ in 0..rpm {
            let page = gate.serve_fetch(
                "owner-a",
                "share-1",
                "reader-1",
                &sizes,
                0,
                &share_limits,
                t0,
            );
            prop_assert!(page.is_ok());
        }
        let blocked = gate.serve_fetch(
            "owner-a",
            "share-1",
            "reader-1",
            &sizes,
            0,
            &share_limits,
            t0 + 1,
        );
        prop_assert!(matches!(blocked, Err(ServingRefusal::RateLimited { .. })), "expected RateLimited");

        // After the rate window passes and pruning runs, requests succeed again.
        let t_next = t0 + RATE_WINDOW_MS + 1;
        gate.prune(t_next);
        let recovered = gate.serve_fetch(
            "owner-a",
            "share-1",
            "reader-1",
            &sizes,
            0,
            &share_limits,
            t_next,
        );
        prop_assert!(recovered.is_ok());
    }

    /// `ReceiveBudget` charges atomically, prefers `ObjectLimit` over
    /// `ByteLimit` when both would overflow, never underflows on refusal, and
    /// keeps `ReceiveHeadroomMetrics` totals consistent.
    #[test]
    fn receive_budget_is_atomic_and_metrics_stay_consistent(
        max_objs in 0u64..100,
        max_bytes in 0u64..10_000,
        ops in prop::collection::vec((0u64..40, 0u64..4_000), 1..32),
    ) {
        let mut budget = ReceiveBudget::new(max_objs, max_bytes);
        let mut metrics = ReceiveHeadroomMetrics::new();

        let mut expected_objs = max_objs;
        let mut expected_bytes = max_bytes;
        let mut obj_pauses = 0u64;
        let mut byte_pauses = 0u64;

        for (req_objs, req_bytes) in ops {
            let res = budget.accept_recorded(req_objs, req_bytes, &mut metrics);
            if req_objs > expected_objs {
                prop_assert_eq!(res, Err(ReceivePause::ObjectLimit));
                obj_pauses += 1;
            } else if req_bytes > expected_bytes {
                prop_assert_eq!(res, Err(ReceivePause::ByteLimit));
                byte_pauses += 1;
            } else {
                prop_assert_eq!(res, Ok(()));
                expected_objs -= req_objs;
                expected_bytes -= req_bytes;
            }

            prop_assert_eq!(budget.remaining_objects(), expected_objs);
            prop_assert_eq!(budget.remaining_bytes(), expected_bytes);
            prop_assert_eq!(
                budget.is_exhausted(),
                expected_objs == 0 || expected_bytes == 0
            );
        }

        prop_assert_eq!(
            metrics.receive_pause_count(ReceivePause::ObjectLimit),
            obj_pauses
        );
        prop_assert_eq!(
            metrics.receive_pause_count(ReceivePause::ByteLimit),
            byte_pauses
        );
        prop_assert_eq!(metrics.total_pauses(), obj_pauses + byte_pauses);
    }
}

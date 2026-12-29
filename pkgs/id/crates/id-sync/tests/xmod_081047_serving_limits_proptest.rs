//! Property-based tests for `id_sync::serving_limits`
//! (Refs #5802, #14841, #24492).
//!
//! Covers effective ceiling clamping and zero-field validation precedence,
//! wire-type JSON round-trips and helper invariants, per-(share, reader)
//! rate-window/retry-after/prune behavior, per-owner all-or-nothing aggregate
//! charging and concurrency accounting, and `ServingGate` cross-layer refusal
//! isolation.

use id_sync::serving_limits::{
    FetchCap, FetchPage, LimitsError, OwnerAggregateLimits, OwnerAggregateTracker, RATE_WINDOW_MS,
    RateLimiter, ServingGate, ServingRefusal, ShareServingLimits,
};
use proptest::prelude::*;

fn share_limits_strategy() -> impl Strategy<Value = ShareServingLimits> {
    (any::<u64>(), any::<u64>(), any::<u32>()).prop_map(
        |(max_objects_per_fetch, max_bytes_per_fetch, max_requests_per_minute)| {
            ShareServingLimits {
                max_objects_per_fetch,
                max_bytes_per_fetch,
                max_requests_per_minute,
            }
        },
    )
}

fn owner_limits_strategy() -> impl Strategy<Value = OwnerAggregateLimits> {
    (any::<u64>(), any::<u64>(), any::<u64>(), any::<u32>()).prop_map(
        |(max_objects_per_window, max_bytes_per_window, window_ms, max_concurrent_fetches)| {
            OwnerAggregateLimits {
                max_objects_per_window,
                max_bytes_per_window,
                window_ms,
                max_concurrent_fetches,
            }
        },
    )
}

fn fetch_cap_strategy() -> impl Strategy<Value = FetchCap> {
    prop_oneof![Just(FetchCap::Objects), Just(FetchCap::Bytes)]
}

fn serving_refusal_strategy() -> impl Strategy<Value = ServingRefusal> {
    prop_oneof![
        any::<u64>().prop_map(|retry_after_ms| ServingRefusal::RateLimited { retry_after_ms }),
        Just(ServingRefusal::OwnerAggregateExceeded),
        Just(ServingRefusal::OwnerConcurrencyExceeded),
    ]
}

proptest! {
    #[test]
    fn prop_effective_clamps_to_ceilings_and_validate_reports_first_zero(
        tuned in share_limits_strategy(),
        ceilings in share_limits_strategy(),
        owner_lim in owner_limits_strategy(),
    ) {
        let eff_tuned = ShareServingLimits::effective(Some(&tuned), &ceilings);
        prop_assert_eq!(
            eff_tuned.max_objects_per_fetch,
            tuned.max_objects_per_fetch.min(ceilings.max_objects_per_fetch)
        );
        prop_assert_eq!(
            eff_tuned.max_bytes_per_fetch,
            tuned.max_bytes_per_fetch.min(ceilings.max_bytes_per_fetch)
        );
        prop_assert_eq!(
            eff_tuned.max_requests_per_minute,
            tuned.max_requests_per_minute.min(ceilings.max_requests_per_minute)
        );

        let defaults = ShareServingLimits::v1_defaults();
        let eff_default = ShareServingLimits::effective(None, &ceilings);
        prop_assert_eq!(
            eff_default.max_objects_per_fetch,
            defaults.max_objects_per_fetch.min(ceilings.max_objects_per_fetch)
        );
        prop_assert_eq!(
            eff_default.max_bytes_per_fetch,
            defaults.max_bytes_per_fetch.min(ceilings.max_bytes_per_fetch)
        );
        prop_assert_eq!(
            eff_default.max_requests_per_minute,
            defaults.max_requests_per_minute.min(ceilings.max_requests_per_minute)
        );

        let expected_share = if tuned.max_objects_per_fetch == 0 {
            Err(LimitsError::Zero("max_objects_per_fetch"))
        } else if tuned.max_bytes_per_fetch == 0 {
            Err(LimitsError::Zero("max_bytes_per_fetch"))
        } else if tuned.max_requests_per_minute == 0 {
            Err(LimitsError::Zero("max_requests_per_minute"))
        } else {
            Ok(())
        };
        prop_assert_eq!(tuned.validate(), expected_share);

        let expected_owner = if owner_lim.max_objects_per_window == 0 {
            Err(LimitsError::Zero("max_objects_per_window"))
        } else if owner_lim.max_bytes_per_window == 0 {
            Err(LimitsError::Zero("max_bytes_per_window"))
        } else if owner_lim.window_ms == 0 {
            Err(LimitsError::Zero("window_ms"))
        } else if owner_lim.max_concurrent_fetches == 0 {
            Err(LimitsError::Zero("max_concurrent_fetches"))
        } else {
            Ok(())
        };
        prop_assert_eq!(owner_lim.validate(), expected_owner);
    }

    #[test]
    fn prop_wire_types_serde_roundtrip_and_stable_names(
        share_lim in share_limits_strategy(),
        owner_lim in owner_limits_strategy(),
        start in any::<u64>(),
        objects in any::<u64>(),
        bytes in any::<u64>(),
        capped_by in prop::option::of(fetch_cap_strategy()),
        resume_from in prop::option::of(any::<u64>()),
        refusal in serving_refusal_strategy(),
    ) {
        let share_json = serde_json::to_string(&share_lim);
        prop_assert!(share_json.is_ok());
        if let Ok(json) = share_json {
            prop_assert_eq!(serde_json::from_str::<ShareServingLimits>(&json).ok(), Some(share_lim));
        }

        let owner_json = serde_json::to_string(&owner_lim);
        prop_assert!(owner_json.is_ok());
        if let Ok(json) = owner_json {
            prop_assert_eq!(serde_json::from_str::<OwnerAggregateLimits>(&json).ok(), Some(owner_lim));
        }

        let page = FetchPage {
            start,
            objects,
            bytes,
            capped_by,
            resume_from,
        };
        prop_assert_eq!(page.is_capped(), capped_by.is_some());
        prop_assert_eq!(page.is_complete(), capped_by.is_none());
        prop_assert_eq!(page.is_empty(), objects == 0);
        prop_assert_eq!(page.end(), start.saturating_add(objects));

        let page_json = serde_json::to_string(&page);
        prop_assert!(page_json.is_ok());
        if let Ok(json) = page_json {
            prop_assert_eq!(serde_json::from_str::<FetchPage>(&json).ok(), Some(page));
        }

        let refusal_json = serde_json::to_string(&refusal);
        prop_assert!(refusal_json.is_ok());
        if let Ok(json) = refusal_json {
            prop_assert_eq!(serde_json::from_str::<ServingRefusal>(&json).ok(), Some(refusal));
        }
        prop_assert_eq!(refusal.is_rate_limited(), refusal.retry_after_ms().is_some());
        match refusal {
            ServingRefusal::RateLimited { retry_after_ms } => {
                prop_assert_eq!(refusal.name(), "rate_limited");
                prop_assert_eq!(refusal.retry_after_ms(), Some(retry_after_ms));
            }
            ServingRefusal::OwnerAggregateExceeded => {
                prop_assert_eq!(refusal.name(), "owner_aggregate_exceeded");
                prop_assert_eq!(refusal.retry_after_ms(), None);
            }
            ServingRefusal::OwnerConcurrencyExceeded => {
                prop_assert_eq!(refusal.name(), "owner_concurrency_exceeded");
                prop_assert_eq!(refusal.retry_after_ms(), None);
            }
        }
    }

    #[test]
    fn prop_rate_limiter_window_budget_retry_after_and_prune_equivalence(
        max_rpm in 1u32..=12,
        t0 in 0u64..=10_000_000,
        offset in 0u64..RATE_WINDOW_MS,
    ) {
        let lim = ShareServingLimits {
            max_objects_per_fetch: 100,
            max_bytes_per_fetch: 10_000,
            max_requests_per_minute: max_rpm,
        };
        let mut rl = RateLimiter::new();
        prop_assert_eq!(rl.tracked_windows(), 0);
        prop_assert_eq!(rl.remaining_requests("share-a", "reader-1", &lim, t0), max_rpm);

        for used in 0..max_rpm {
            prop_assert_eq!(rl.check("share-a", "reader-1", &lim, t0), Ok(()));
            prop_assert_eq!(
                rl.remaining_requests("share-a", "reader-1", &lim, t0),
                max_rpm.saturating_sub(used.saturating_add(1))
            );
        }

        let probe_t = t0.saturating_add(offset);
        let expected_retry = RATE_WINDOW_MS.saturating_sub(offset);
        prop_assert_eq!(
            rl.check("share-a", "reader-1", &lim, probe_t),
            Err(ServingRefusal::RateLimited {
                retry_after_ms: expected_retry,
            })
        );
        prop_assert_eq!(rl.remaining_requests("share-a", "reader-1", &lim, probe_t), 0);

        // Distinct share or distinct reader has independent headroom.
        prop_assert_eq!(rl.check("share-b", "reader-1", &lim, probe_t), Ok(()));
        prop_assert_eq!(rl.check("share-a", "reader-2", &lim, probe_t), Ok(()));
        prop_assert_eq!(rl.tracked_windows(), 3);

        // Once the initial window expires, headroom resets and prune reclaims expired state.
        let reset_t = t0.saturating_add(RATE_WINDOW_MS);
        prop_assert_eq!(rl.remaining_requests("share-a", "reader-1", &lim, reset_t), max_rpm);
        let after_all = probe_t.saturating_add(RATE_WINDOW_MS);
        rl.prune(after_all);
        prop_assert_eq!(rl.tracked_windows(), 0);
        prop_assert_eq!(rl.check("share-a", "reader-1", &lim, after_all), Ok(()));
    }

    #[test]
    fn prop_owner_aggregate_all_or_nothing_charge_and_concurrency_balance(
        max_obj in 1u64..=50,
        max_bytes in 1u64..=5_000,
        window_ms in 100u64..=60_000,
        max_conc in 1u32..=8,
        t0 in 0u64..=1_000_000,
        charges in prop::collection::vec((0u64..=30, 0u64..=3_000), 1..=12),
    ) {
        let lim = OwnerAggregateLimits {
            max_objects_per_window: max_obj,
            max_bytes_per_window: max_bytes,
            window_ms,
            max_concurrent_fetches: max_conc,
        };
        let mut tracker = OwnerAggregateTracker::new(lim);
        prop_assert_eq!(*tracker.limits(), lim);

        let mut used_obj = 0u64;
        let mut used_bytes = 0u64;
        for (obj, bytes) in charges {
            let fits = used_obj.saturating_add(obj) <= max_obj
                && used_bytes.saturating_add(bytes) <= max_bytes;
            let res = tracker.charge("owner-1", obj, bytes, t0);
            if fits {
                prop_assert_eq!(res, Ok(()));
                used_obj = used_obj.saturating_add(obj);
                used_bytes = used_bytes.saturating_add(bytes);
            } else {
                prop_assert_eq!(res, Err(ServingRefusal::OwnerAggregateExceeded));
            }
            prop_assert_eq!(
                tracker.remaining_budget("owner-1", t0),
                (
                    max_obj.saturating_sub(used_obj),
                    max_bytes.saturating_sub(used_bytes),
                )
            );
        }

        for n in 1..=max_conc {
            prop_assert_eq!(tracker.begin_fetch("owner-1"), Ok(()));
            prop_assert_eq!(tracker.in_flight_count("owner-1"), n);
            prop_assert_eq!(
                tracker.in_flight_count("owner-1")
                    .saturating_add(tracker.remaining_concurrent_fetches("owner-1")),
                max_conc
            );
        }
        prop_assert_eq!(
            tracker.begin_fetch("owner-1"),
            Err(ServingRefusal::OwnerConcurrencyExceeded)
        );

        // Pruning at window expiry retains the owner window while fetches are in flight.
        let expired_t = t0.saturating_add(window_ms);
        tracker.prune(expired_t);
        prop_assert_eq!(tracker.tracked_windows(), 1);

        // Draining all in-flight fetches plus extra no-op calls lets prune evict the window.
        for _ in 0..max_conc.saturating_add(2) {
            tracker.end_fetch("owner-1");
        }
        prop_assert_eq!(tracker.in_flight_count("owner-1"), 0);
        prop_assert_eq!(tracker.remaining_concurrent_fetches("owner-1"), max_conc);
        tracker.prune(expired_t);
        prop_assert_eq!(tracker.tracked_windows(), 0);
        prop_assert_eq!(tracker.remaining_budget("owner-1", expired_t), (max_obj, max_bytes));
    }

    #[test]
    fn prop_serving_gate_aggregate_refusal_never_spends_rate_slot_and_rate_short_circuits(
        owner_obj_cap in 1u64..=4,
        max_rpm in 1u32..=5,
        retries in 1usize..=4,
        t0 in 0u64..=1_000_000,
    ) {
        let owner_lim = OwnerAggregateLimits {
            max_objects_per_window: owner_obj_cap,
            max_bytes_per_window: 100_000,
            window_ms: 60_000,
            max_concurrent_fetches: 4,
        };
        let share_lim = ShareServingLimits {
            max_objects_per_fetch: owner_obj_cap.saturating_add(2),
            max_bytes_per_fetch: 100_000,
            max_requests_per_minute: max_rpm,
        };
        let mut gate = ServingGate::new(owner_lim);

        let too_large_len = usize::try_from(owner_obj_cap.saturating_add(1)).unwrap_or(5);
        let oversize_snapshot = vec![10u64; too_large_len];
        for _ in 0..retries {
            prop_assert_eq!(
                gate.serve_fetch(
                    "owner-x",
                    "share-x",
                    "reader-x",
                    &oversize_snapshot,
                    0,
                    &share_lim,
                    t0,
                ),
                Err(ServingRefusal::OwnerAggregateExceeded)
            );
            // Aggregate refusal must never consume a rate-limiter slot or budget.
            prop_assert_eq!(gate.remaining_requests("share-x", "reader-x", &share_lim, t0), max_rpm);
            prop_assert_eq!(gate.owner_remaining_budget("owner-x", t0), (owner_obj_cap, 100_000));
        }

        let single_obj = [10u64];
        let max_rpm_u64 = u64::from(max_rpm);
        let admitted_limit = owner_obj_cap.min(max_rpm_u64);
        for _ in 0..admitted_limit {
            let res = gate.serve_fetch(
                "owner-x",
                "share-x",
                "reader-x",
                &single_obj,
                0,
                &share_lim,
                t0,
            );
            prop_assert!(res.is_ok());
        }

        // If rate cap ran out before aggregate budget, rate-limit short-circuits without charging.
        if max_rpm_u64 < owner_obj_cap {
            let budget_before = gate.owner_remaining_budget("owner-x", t0);
            let res = gate.serve_fetch(
                "owner-x",
                "share-x",
                "reader-x",
                &single_obj,
                0,
                &share_lim,
                t0,
            );
            prop_assert!(matches!(res, Err(ServingRefusal::RateLimited { .. })), "expected RateLimited refusal");
            prop_assert_eq!(gate.owner_remaining_budget("owner-x", t0), budget_before);
        }
    }
}

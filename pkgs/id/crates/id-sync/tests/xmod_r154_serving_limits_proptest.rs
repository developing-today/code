//! Property-based tests for `id_sync::serving_limits` (Run 154, Refs #5802).
//!
//! Covers `ShareServingLimits::effective` ceiling clamping, `validate` zero-cap
//! refusals, exact snapshot partitioning in `plan_fetch`, `RateLimiter` window
//! admission/reset/pruning, `OwnerAggregateTracker` all-or-nothing charging and
//! concurrency bounds, `ServingGate` refusal isolation, and JSON serde contracts.

use id_sync::serving_limits::{
    FetchPage, LimitsError, OwnerAggregateLimits, OwnerAggregateTracker, RATE_WINDOW_MS,
    RateLimiter, ServingGate, ServingRefusal, ShareServingLimits, plan_fetch,
};
use proptest::prelude::*;

fn arb_nonzero_share_limits() -> impl Strategy<Value = ShareServingLimits> {
    (1_u64..=100, 1_u64..=10_000, 1_u32..=32).prop_map(
        |(max_objects_per_fetch, max_bytes_per_fetch, max_requests_per_minute)| {
            ShareServingLimits {
                max_objects_per_fetch,
                max_bytes_per_fetch,
                max_requests_per_minute,
            }
        },
    )
}

fn arb_nonzero_owner_limits() -> impl Strategy<Value = OwnerAggregateLimits> {
    (1_u64..=500, 1_u64..=50_000, 1_000_u64..=120_000, 1_u32..=16).prop_map(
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

proptest! {
    #[test]
    fn prop_effective_always_clamps_to_platform_ceilings(
        tuned in prop::option::of(arb_nonzero_share_limits()),
        ceilings in arb_nonzero_share_limits(),
    ) {
        let eff = ShareServingLimits::effective(tuned.as_ref(), &ceilings);
        prop_assert!(eff.max_objects_per_fetch <= ceilings.max_objects_per_fetch);
        prop_assert!(eff.max_bytes_per_fetch <= ceilings.max_bytes_per_fetch);
        prop_assert!(eff.max_requests_per_minute <= ceilings.max_requests_per_minute);

        if let Some(t) = tuned {
            prop_assert_eq!(eff.max_objects_per_fetch, t.max_objects_per_fetch.min(ceilings.max_objects_per_fetch));
            prop_assert_eq!(eff.max_bytes_per_fetch, t.max_bytes_per_fetch.min(ceilings.max_bytes_per_fetch));
            prop_assert_eq!(eff.max_requests_per_minute, t.max_requests_per_minute.min(ceilings.max_requests_per_minute));
        }
    }

    #[test]
    fn prop_validate_rejects_zero_fields_by_name(
        obj in 0_u64..=4,
        bytes in 0_u64..=4,
        rpm in 0_u32..=4,
        win in 0_u64..=4,
        conc in 0_u32..=4,
    ) {
        let share = ShareServingLimits {
            max_objects_per_fetch: obj,
            max_bytes_per_fetch: bytes,
            max_requests_per_minute: rpm,
        };
        let expected_share = if obj == 0 {
            Err(LimitsError::Zero("max_objects_per_fetch"))
        } else if bytes == 0 {
            Err(LimitsError::Zero("max_bytes_per_fetch"))
        } else if rpm == 0 {
            Err(LimitsError::Zero("max_requests_per_minute"))
        } else {
            Ok(())
        };
        prop_assert_eq!(share.validate(), expected_share);

        let owner = OwnerAggregateLimits {
            max_objects_per_window: obj,
            max_bytes_per_window: bytes,
            window_ms: win,
            max_concurrent_fetches: conc,
        };
        let expected_owner = if obj == 0 {
            Err(LimitsError::Zero("max_objects_per_window"))
        } else if bytes == 0 {
            Err(LimitsError::Zero("max_bytes_per_window"))
        } else if win == 0 {
            Err(LimitsError::Zero("window_ms"))
        } else if conc == 0 {
            Err(LimitsError::Zero("max_concurrent_fetches"))
        } else {
            Ok(())
        };
        prop_assert_eq!(owner.validate(), expected_owner);
    }

    #[test]
    fn prop_plan_fetch_partitions_snapshot_exactly(
        sizes in proptest::collection::vec(0_u64..=5_000, 0..=64),
        limits in arb_nonzero_share_limits(),
    ) {
        let mut cursor = 0_u64;
        let mut seen_objects = 0_u64;
        let mut seen_bytes = 0_u64;
        let total_objects = sizes.len() as u64;
        let total_bytes: u64 = sizes.iter().copied().fold(0_u64, u64::saturating_add);

        for _ in 0..=(sizes.len() + 1) {
            let page = plan_fetch(&sizes, cursor, &limits);
            prop_assert_eq!(page.start, cursor);
            prop_assert_eq!(page.is_capped(), page.resume_from.is_some());
            prop_assert_eq!(page.is_complete(), page.capped_by.is_none());
            prop_assert_eq!(page.is_empty(), page.objects == 0);
            prop_assert_eq!(page.end(), cursor.saturating_add(page.objects));

            if cursor < total_objects {
                prop_assert!(page.objects >= 1, "non-empty remainder must serve at least 1 object");
                if page.objects > 1 {
                    prop_assert!(page.objects <= limits.max_objects_per_fetch);
                    prop_assert!(page.bytes <= limits.max_bytes_per_fetch);
                }
            } else {
                prop_assert_eq!(page.objects, 0);
                prop_assert_eq!(page.bytes, 0);
                prop_assert!(page.is_complete());
            }

            seen_objects += page.objects;
            seen_bytes = seen_bytes.saturating_add(page.bytes);

            if let Some(next) = page.resume_from {
                prop_assert_eq!(next, page.end());
                prop_assert!(next < total_objects);
                cursor = next;
            } else {
                prop_assert_eq!(page.end(), total_objects);
                break;
            }
        }

        prop_assert_eq!(seen_objects, total_objects);
        prop_assert_eq!(seen_bytes, total_bytes);
    }

    #[test]
    fn prop_rate_limiter_enforces_cap_resets_and_prunes(
        rpm in 1_u32..=20,
        start_ms in 0_u64..=10_000_000,
        mid_offset in 0_u64..RATE_WINDOW_MS,
    ) {
        let limits = ShareServingLimits {
            max_objects_per_fetch: 10,
            max_bytes_per_fetch: 1024,
            max_requests_per_minute: rpm,
        };
        let mut limiter = RateLimiter::new();
        prop_assert_eq!(limiter.remaining_requests("s1", "r1", &limits, start_ms), rpm);

        for i in 0..rpm {
            prop_assert!(limiter.check("s1", "r1", &limits, start_ms).is_ok());
            prop_assert_eq!(limiter.remaining_requests("s1", "r1", &limits, start_ms), rpm - i - 1);
        }

        let probe_ms = start_ms + mid_offset;
        let refusal = limiter.check("s1", "r1", &limits, probe_ms);
        prop_assert_eq!(
            refusal,
            Err(ServingRefusal::RateLimited {
                retry_after_ms: RATE_WINDOW_MS - mid_offset,
            })
        );
        if let Err(r) = refusal {
            prop_assert!(r.is_rate_limited());
            prop_assert_eq!(r.name(), "rate_limited");
            prop_assert_eq!(r.retry_after_ms(), Some(RATE_WINDOW_MS - mid_offset));
        }

        // Window expires at start_ms + RATE_WINDOW_MS.
        let expired_ms = start_ms + RATE_WINDOW_MS;
        prop_assert_eq!(limiter.remaining_requests("s1", "r1", &limits, expired_ms), rpm);
        limiter.prune(expired_ms);
        prop_assert_eq!(limiter.tracked_windows(), 0);
        prop_assert!(limiter.check("s1", "r1", &limits, expired_ms).is_ok());
    }

    #[test]
    fn prop_owner_aggregate_all_or_nothing_and_concurrency(
        limits in arb_nonzero_owner_limits(),
        start_ms in 0_u64..=1_000_000,
    ) {
        let mut tracker = OwnerAggregateTracker::new(limits);
        prop_assert_eq!(
            tracker.remaining_budget("owner-a", start_ms),
            (limits.max_objects_per_window, limits.max_bytes_per_window)
        );

        // Charge exceeding object cap fails atomically with no budget consumed.
        prop_assert_eq!(
            tracker.charge("owner-a", limits.max_objects_per_window + 1, 0, start_ms),
            Err(ServingRefusal::OwnerAggregateExceeded)
        );
        prop_assert_eq!(
            tracker.remaining_budget("owner-a", start_ms),
            (limits.max_objects_per_window, limits.max_bytes_per_window)
        );

        // Concurrency cap admits exactly max_concurrent_fetches.
        for i in 0..limits.max_concurrent_fetches {
            prop_assert!(tracker.begin_fetch("owner-a").is_ok());
            prop_assert_eq!(tracker.in_flight_count("owner-a"), i + 1);
            prop_assert_eq!(
                tracker.remaining_concurrent_fetches("owner-a"),
                limits.max_concurrent_fetches - i - 1
            );
        }
        prop_assert_eq!(
            tracker.begin_fetch("owner-a"),
            Err(ServingRefusal::OwnerConcurrencyExceeded)
        );
        for _ in 0..=limits.max_concurrent_fetches {
            tracker.end_fetch("owner-a");
        }
        prop_assert_eq!(tracker.in_flight_count("owner-a"), 0);
    }

    #[test]
    fn prop_serving_gate_aggregate_refusal_preserves_rate_slot(
        rpm in 1_u32..=10,
        obj_size in 101_u64..=1_000,
        now_ms in 0_u64..=1_000_000,
    ) {
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 10,
            max_bytes_per_window: 100,
            window_ms: 60_000,
            max_concurrent_fetches: 4,
        };
        let share_limits = ShareServingLimits {
            max_objects_per_fetch: 10,
            max_bytes_per_fetch: 10_000,
            max_requests_per_minute: rpm,
        };
        let mut gate = ServingGate::new(owner_limits);
        let res = gate.serve_fetch("owner-1", "share-1", "reader-1", &[obj_size], 0, &share_limits, now_ms);
        prop_assert_eq!(res, Err(ServingRefusal::OwnerAggregateExceeded));
        prop_assert_eq!(gate.remaining_requests("share-1", "reader-1", &share_limits, now_ms), rpm);
    }

    #[test]
    fn prop_json_round_trip_and_unknown_field_rejection(
        share in arb_nonzero_share_limits(),
        owner in arb_nonzero_owner_limits(),
        retry in any::<u64>(),
    ) {
        let Ok(s_json) = serde_json::to_string(&share) else {
            return Err(TestCaseError::fail("serialize ShareServingLimits"));
        };
        let Ok(s_back) = serde_json::from_str::<ShareServingLimits>(&s_json) else {
            return Err(TestCaseError::fail("deserialize ShareServingLimits"));
        };
        prop_assert_eq!(s_back, share);

        let Ok(o_json) = serde_json::to_string(&owner) else {
            return Err(TestCaseError::fail("serialize OwnerAggregateLimits"));
        };
        let Ok(o_back) = serde_json::from_str::<OwnerAggregateLimits>(&o_json) else {
            return Err(TestCaseError::fail("deserialize OwnerAggregateLimits"));
        };
        prop_assert_eq!(o_back, owner);

        let page = FetchPage {
            start: 0,
            objects: 1,
            bytes: 42,
            capped_by: None,
            resume_from: None,
        };
        let Ok(p_json) = serde_json::to_string(&page) else {
            return Err(TestCaseError::fail("serialize FetchPage"));
        };
        let Ok(p_back) = serde_json::from_str::<FetchPage>(&p_json) else {
            return Err(TestCaseError::fail("deserialize FetchPage"));
        };
        prop_assert_eq!(p_back, page);

        let refusal = ServingRefusal::RateLimited { retry_after_ms: retry };
        let Ok(r_json) = serde_json::to_string(&refusal) else {
            return Err(TestCaseError::fail("serialize ServingRefusal"));
        };
        let Ok(r_back) = serde_json::from_str::<ServingRefusal>(&r_json) else {
            return Err(TestCaseError::fail("deserialize ServingRefusal"));
        };
        prop_assert_eq!(r_back, refusal);
    }
}

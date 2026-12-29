#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based tests for `id_sync::serving_limits` (Refs #5802, #14841, #4406, #25105).

use id_sync::serving_limits::{
    FetchCap, FetchPage, LimitsError, OwnerAggregateLimits, OwnerAggregateTracker, RATE_WINDOW_MS,
    RateLimiter, ServingGate, ServingRefusal, ShareServingLimits, plan_fetch,
};
use proptest::prelude::*;

fn arb_share_limits() -> impl Strategy<Value = ShareServingLimits> {
    (1u64..16, 1u64..4_096, 1u32..32).prop_map(
        |(max_objects_per_fetch, max_bytes_per_fetch, max_requests_per_minute)| {
            ShareServingLimits {
                max_objects_per_fetch,
                max_bytes_per_fetch,
                max_requests_per_minute,
            }
        },
    )
}

fn arb_owner_limits() -> impl Strategy<Value = OwnerAggregateLimits> {
    (1u64..64, 1u64..16_384, 1u64..120_000, 1u32..16).prop_map(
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
    fn share_limits_effective_always_clamps_to_platform_ceilings(
        owner_obj in 0u64..100_000,
        owner_bytes in 0u64..500_000_000,
        owner_rpm in 0u32..500,
        ceil_obj in 0u64..100_000,
        ceil_bytes in 0u64..500_000_000,
        ceil_rpm in 0u32..500,
        has_owner in any::<bool>(),
    ) {
        let owner = ShareServingLimits {
            max_objects_per_fetch: owner_obj,
            max_bytes_per_fetch: owner_bytes,
            max_requests_per_minute: owner_rpm,
        };
        let ceilings = ShareServingLimits {
            max_objects_per_fetch: ceil_obj,
            max_bytes_per_fetch: ceil_bytes,
            max_requests_per_minute: ceil_rpm,
        };

        let eff = ShareServingLimits::effective(has_owner.then_some(&owner), &ceilings);
        prop_assert!(eff.max_objects_per_fetch <= ceilings.max_objects_per_fetch);
        prop_assert!(eff.max_bytes_per_fetch <= ceilings.max_bytes_per_fetch);
        prop_assert!(eff.max_requests_per_minute <= ceilings.max_requests_per_minute);

        if has_owner {
            prop_assert!(eff.max_objects_per_fetch <= owner.max_objects_per_fetch);
            prop_assert!(eff.max_bytes_per_fetch <= owner.max_bytes_per_fetch);
            prop_assert!(eff.max_requests_per_minute <= owner.max_requests_per_minute);
        } else {
            let defaults = ShareServingLimits::v1_defaults();
            prop_assert!(eff.max_objects_per_fetch <= defaults.max_objects_per_fetch);
            prop_assert!(eff.max_bytes_per_fetch <= defaults.max_bytes_per_fetch);
            prop_assert!(eff.max_requests_per_minute <= defaults.max_requests_per_minute);
        }
    }

    #[test]
    fn validate_rejects_any_zero_field_and_accepts_all_nonzero(
        s_obj in 0u64..4,
        s_bytes in 0u64..4,
        s_rpm in 0u32..4,
        o_obj in 0u64..4,
        o_bytes in 0u64..4,
        o_win in 0u64..4,
        o_conc in 0u32..4,
    ) {
        let share = ShareServingLimits {
            max_objects_per_fetch: s_obj,
            max_bytes_per_fetch: s_bytes,
            max_requests_per_minute: s_rpm,
        };
        let expected_share = if s_obj == 0 {
            Err(LimitsError::Zero("max_objects_per_fetch"))
        } else if s_bytes == 0 {
            Err(LimitsError::Zero("max_bytes_per_fetch"))
        } else if s_rpm == 0 {
            Err(LimitsError::Zero("max_requests_per_minute"))
        } else {
            Ok(())
        };
        prop_assert_eq!(share.validate(), expected_share);

        let owner = OwnerAggregateLimits {
            max_objects_per_window: o_obj,
            max_bytes_per_window: o_bytes,
            window_ms: o_win,
            max_concurrent_fetches: o_conc,
        };
        let expected_owner = if o_obj == 0 {
            Err(LimitsError::Zero("max_objects_per_window"))
        } else if o_bytes == 0 {
            Err(LimitsError::Zero("max_bytes_per_window"))
        } else if o_win == 0 {
            Err(LimitsError::Zero("window_ms"))
        } else if o_conc == 0 {
            Err(LimitsError::Zero("max_concurrent_fetches"))
        } else {
            Ok(())
        };
        prop_assert_eq!(owner.validate(), expected_owner);
    }

    #[test]
    fn plan_fetch_partitions_snapshot_exactly_without_silent_drops(
        object_sizes in prop::collection::vec(0u64..1_024, 0..64),
        limits in arb_share_limits(),
    ) {
        let mut cursor = 0u64;
        let mut total_objects = 0u64;
        let mut total_bytes = 0u64;
        let expected_bytes: u64 = object_sizes
            .iter()
            .fold(0u64, |acc, &sz| acc.saturating_add(sz));

        loop {
            let page = plan_fetch(&object_sizes, cursor, &limits);
            prop_assert_eq!(page.start, cursor);
            prop_assert_eq!(page.is_capped(), !page.is_complete());
            prop_assert_eq!(page.capped_by.is_some(), page.resume_from.is_some());
            prop_assert_eq!(page.is_empty(), page.objects == 0);
            prop_assert_eq!(page.end(), page.start.saturating_add(page.objects));

            if page.objects > 1 {
                prop_assert!(page.objects <= limits.max_objects_per_fetch);
                prop_assert!(page.bytes <= limits.max_bytes_per_fetch);
            }

            total_objects = total_objects.saturating_add(page.objects);
            total_bytes = total_bytes.saturating_add(page.bytes);

            match page.resume_from {
                Some(next) => {
                    prop_assert!(page.objects >= 1);
                    prop_assert_eq!(next, page.end());
                    prop_assert!(next < object_sizes.len() as u64);
                    cursor = next;
                }
                None => {
                    prop_assert_eq!(page.capped_by, None);
                    break;
                }
            }
        }

        prop_assert_eq!(total_objects, object_sizes.len() as u64);
        prop_assert_eq!(total_bytes, expected_bytes);
    }

    #[test]
    fn wire_types_round_trip_json_and_reject_unknown_fields(
        share in arb_share_limits(),
        owner in arb_owner_limits(),
        start in 0u64..1000,
        objects in 0u64..1000,
        bytes in 0u64..100_000,
        cap_choice in 0u8..3,
        retry_ms in 0u64..RATE_WINDOW_MS,
    ) {
        let share_json = serde_json::to_string(&share).unwrap();
        let share_back: ShareServingLimits = serde_json::from_str(&share_json).unwrap();
        prop_assert_eq!(share_back, share);

        let owner_json = serde_json::to_string(&owner).unwrap();
        let owner_back: OwnerAggregateLimits = serde_json::from_str(&owner_json).unwrap();
        prop_assert_eq!(owner_back, owner);

        let (capped_by, resume_from) = match cap_choice {
            0 => (None, None),
            1 => (Some(FetchCap::Objects), Some(start.saturating_add(objects))),
            _ => (Some(FetchCap::Bytes), Some(start.saturating_add(objects))),
        };
        let page = FetchPage {
            start,
            objects,
            bytes,
            capped_by,
            resume_from,
        };
        let page_json = serde_json::to_string(&page).unwrap();
        let page_back: FetchPage = serde_json::from_str(&page_json).unwrap();
        prop_assert_eq!(page_back, page);

        for refusal in [
            ServingRefusal::RateLimited { retry_after_ms: retry_ms },
            ServingRefusal::OwnerAggregateExceeded,
            ServingRefusal::OwnerConcurrencyExceeded,
        ] {
            let r_json = serde_json::to_string(&refusal).unwrap();
            let r_back: ServingRefusal = serde_json::from_str(&r_json).unwrap();
            prop_assert_eq!(r_back, refusal);
            prop_assert_eq!(refusal.is_rate_limited(), refusal.retry_after_ms().is_some());
        }

        // deny_unknown_fields enforcement on wire structs.
        let bad_share = "{\"max_objects_per_fetch\":1,\"max_bytes_per_fetch\":1,\"max_requests_per_minute\":1,\"extra\":true}";
        prop_assert!(serde_json::from_str::<ShareServingLimits>(bad_share).is_err());
    }

    #[test]
    fn rate_limiter_enforces_exact_window_and_resets_after_rate_window_ms(
        rpm in 1u32..16,
        t0 in 0u64..1_000_000,
        offset in 0u64..RATE_WINDOW_MS,
    ) {
        let limits = ShareServingLimits {
            max_objects_per_fetch: 10,
            max_bytes_per_fetch: 1_000,
            max_requests_per_minute: rpm,
        };
        let mut limiter = RateLimiter::new();
        prop_assert_eq!(limiter.remaining_requests("s1", "r1", &limits, t0), rpm);

        for i in 0..rpm {
            prop_assert_eq!(limiter.check("s1", "r1", &limits, t0), Ok(()));
            prop_assert_eq!(
                limiter.remaining_requests("s1", "r1", &limits, t0),
                rpm - i - 1
            );
        }

        let t_mid = t0.saturating_add(offset);
        let refused = limiter.check("s1", "r1", &limits, t_mid);
        let expected_retry = t0.saturating_add(RATE_WINDOW_MS).saturating_sub(t_mid);
        prop_assert_eq!(
            refused,
            Err(ServingRefusal::RateLimited {
                retry_after_ms: expected_retry,
            })
        );

        let t_next = t0.saturating_add(RATE_WINDOW_MS);
        limiter.prune(t_next);
        prop_assert_eq!(limiter.tracked_windows(), 0);
        prop_assert_eq!(limiter.remaining_requests("s1", "r1", &limits, t_next), rpm);
        prop_assert_eq!(limiter.check("s1", "r1", &limits, t_next), Ok(()));
    }

    #[test]
    fn serving_gate_aggregate_refusal_never_consumes_rate_slot(
        owner_limits in arb_owner_limits(),
        rpm in 1u32..8,
        t0 in 0u64..500_000,
    ) {
        let share_limits = ShareServingLimits {
            max_objects_per_fetch: owner_limits.max_objects_per_window.saturating_add(4),
            max_bytes_per_fetch: owner_limits.max_bytes_per_window.saturating_add(4),
            max_requests_per_minute: rpm,
        };
        let mut gate = ServingGate::new(owner_limits);

        // Single object exceeding owner's aggregate byte ceiling triggers OwnerAggregateExceeded.
        let oversized = vec![owner_limits.max_bytes_per_window.saturating_add(1)];
        let res = gate.serve_fetch("owner-a", "share-a", "reader-a", &oversized, 0, &share_limits, t0);
        prop_assert_eq!(res, Err(ServingRefusal::OwnerAggregateExceeded));
        // Rate headroom must remain completely untouched.
        prop_assert_eq!(gate.remaining_requests("share-a", "reader-a", &share_limits, t0), rpm);
        prop_assert_eq!(
            gate.owner_remaining_budget("owner-a", t0),
            (owner_limits.max_objects_per_window, owner_limits.max_bytes_per_window)
        );
    }

    #[test]
    fn owner_concurrency_tracks_begin_end_and_preserves_window_during_prune(
        owner_limits in arb_owner_limits(),
        t0 in 0u64..500_000,
    ) {
        let mut tracker = OwnerAggregateTracker::new(owner_limits);
        // Record a small charge so a window exists.
        prop_assert_eq!(tracker.charge("owner-a", 1, 1, t0), Ok(()));
        prop_assert_eq!(tracker.tracked_windows(), 1);

        for i in 0..owner_limits.max_concurrent_fetches {
            prop_assert_eq!(tracker.begin_fetch("owner-a"), Ok(()));
            prop_assert_eq!(tracker.in_flight_count("owner-a"), i + 1);
            prop_assert_eq!(
                tracker.remaining_concurrent_fetches("owner-a"),
                owner_limits.max_concurrent_fetches - i - 1
            );
        }
        prop_assert_eq!(
            tracker.begin_fetch("owner-a"),
            Err(ServingRefusal::OwnerConcurrencyExceeded)
        );

        // Pruning after window expiry preserves the window while fetches are in flight.
        let t_after = t0.saturating_add(owner_limits.window_ms);
        tracker.prune(t_after);
        prop_assert_eq!(tracker.tracked_windows(), 1);

        for _ in 0..owner_limits.max_concurrent_fetches {
            tracker.end_fetch("owner-a");
        }
        // Extra end_fetch is a safe no-op.
        tracker.end_fetch("owner-a");
        prop_assert_eq!(tracker.in_flight_count("owner-a"), 0);

        tracker.prune(t_after);
        prop_assert_eq!(tracker.tracked_windows(), 0);
    }
}

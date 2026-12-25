#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based tests for `id_sync::serving_limits`
//! (Run 73 audit, Refs #4406, Refs #20785).

use id_sync::serving_limits::{
    FetchPage, LimitsError, OwnerAggregateLimits, OwnerAggregateTracker, RATE_WINDOW_MS,
    RateLimiter, ServingRefusal, ShareServingLimits, plan_fetch,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn effective_clamps_field_by_field_and_roundtrips_json(
        owner_obj in 1u64..=100_000,
        owner_bytes in 1u64..=500_000_000,
        owner_rpm in 1u32..=1_000,
        ceil_obj in 1u64..=100_000,
        ceil_bytes in 1u64..=500_000_000,
        ceil_rpm in 1u32..=1_000,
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

        let eff = ShareServingLimits::effective(Some(&owner), &ceil);
        prop_assert_eq!(eff.max_objects_per_fetch, owner_obj.min(ceil_obj));
        prop_assert_eq!(eff.max_bytes_per_fetch, owner_bytes.min(ceil_bytes));
        prop_assert_eq!(eff.max_requests_per_minute, owner_rpm.min(ceil_rpm));
        prop_assert_eq!(eff.validate(), Ok(()));

        let json = serde_json::to_string(&eff).expect("serialize ShareServingLimits");
        let back: ShareServingLimits =
            serde_json::from_str(&json).expect("deserialize ShareServingLimits");
        prop_assert_eq!(back, eff);

        let default_eff = ShareServingLimits::effective(None, &ceil);
        prop_assert!(default_eff.max_objects_per_fetch <= ceil.max_objects_per_fetch);
        prop_assert!(default_eff.max_bytes_per_fetch <= ceil.max_bytes_per_fetch);
        prop_assert!(default_eff.max_requests_per_minute <= ceil.max_requests_per_minute);
    }

    #[test]
    fn validate_rejects_any_zero_limit_by_field_name(
        max_obj in 0u64..=4,
        max_bytes in 0u64..=4,
        max_rpm in 0u32..=4,
        window_ms in 0u64..=4,
        max_conc in 0u32..=4,
    ) {
        let share = ShareServingLimits {
            max_objects_per_fetch: max_obj,
            max_bytes_per_fetch: max_bytes,
            max_requests_per_minute: max_rpm,
        };
        match share.validate() {
            Ok(()) => {
                prop_assert!(max_obj > 0 && max_bytes > 0 && max_rpm > 0);
            }
            Err(LimitsError::Zero(field)) => {
                if max_obj == 0 {
                    prop_assert_eq!(field, "max_objects_per_fetch");
                } else if max_bytes == 0 {
                    prop_assert_eq!(field, "max_bytes_per_fetch");
                } else {
                    prop_assert_eq!(field, "max_requests_per_minute");
                }
            }
        }

        let owner = OwnerAggregateLimits {
            max_objects_per_window: max_obj,
            max_bytes_per_window: max_bytes,
            window_ms,
            max_concurrent_fetches: max_conc,
        };
        match owner.validate() {
            Ok(()) => {
                prop_assert!(max_obj > 0 && max_bytes > 0 && window_ms > 0 && max_conc > 0);
            }
            Err(LimitsError::Zero(field)) => {
                if max_obj == 0 {
                    prop_assert_eq!(field, "max_objects_per_window");
                } else if max_bytes == 0 {
                    prop_assert_eq!(field, "max_bytes_per_window");
                } else if window_ms == 0 {
                    prop_assert_eq!(field, "window_ms");
                } else {
                    prop_assert_eq!(field, "max_concurrent_fetches");
                }
            }
        }
    }

    #[test]
    fn plan_fetch_paginates_entire_snapshot_and_roundtrips_pages(
        object_sizes in prop::collection::vec(1u64..=500, 0..=40),
        max_objects in 1u64..=12,
        max_bytes in 500u64..=2_500,
    ) {
        let limits = ShareServingLimits {
            max_objects_per_fetch: max_objects,
            max_bytes_per_fetch: max_bytes,
            max_requests_per_minute: 60,
        };

        let mut from = 0u64;
        let mut total_objects = 0u64;
        let mut total_bytes = 0u64;
        let mut steps = 0usize;

        loop {
            steps += 1;
            prop_assert!(steps <= object_sizes.len() + 2, "pagination must terminate");

            let page = plan_fetch(&object_sizes, from, &limits);
            prop_assert_eq!(page.start, from);
            prop_assert_eq!(page.end(), page.start.saturating_add(page.objects));
            prop_assert_eq!(page.is_capped(), page.capped_by.is_some());
            prop_assert_eq!(page.is_capped(), page.resume_from.is_some());
            prop_assert_ne!(page.is_capped(), page.is_complete());
            prop_assert!(page.objects <= max_objects);

            let encoded = serde_json::to_string(&page).expect("serialize FetchPage");
            let decoded: FetchPage =
                serde_json::from_str(&encoded).expect("deserialize FetchPage");
            prop_assert_eq!(decoded, page);

            total_objects = total_objects.saturating_add(page.objects);
            total_bytes = total_bytes.saturating_add(page.bytes);

            if let Some(next) = page.resume_from {
                prop_assert!(next > from, "resume_from must strictly advance");
                from = next;
            } else {
                break;
            }
        }

        let expected_objects = u64::try_from(object_sizes.len()).expect("len fits u64");
        let expected_bytes: u64 = object_sizes.iter().copied().sum();
        prop_assert_eq!(total_objects, expected_objects);
        prop_assert_eq!(total_bytes, expected_bytes);
    }

    #[test]
    fn rate_limiter_enforces_exact_quota_and_resets_after_window(
        quota in 1u32..=15,
        start_ms in 1_000u64..=10_000_000,
    ) {
        let limits = ShareServingLimits {
            max_objects_per_fetch: 100,
            max_bytes_per_fetch: 10_000,
            max_requests_per_minute: quota,
        };
        let mut rl = RateLimiter::new();

        for i in 0..quota {
            let rem_before = rl.remaining_requests("share-a", "reader-1", &limits, start_ms);
            prop_assert_eq!(rem_before, quota - i);
            prop_assert_eq!(rl.check("share-a", "reader-1", &limits, start_ms), Ok(()));
        }

        prop_assert_eq!(
            rl.remaining_requests("share-a", "reader-1", &limits, start_ms),
            0
        );
        let refused = rl
            .check("share-a", "reader-1", &limits, start_ms + 10)
            .expect_err("quota exhausted");
        prop_assert!(refused.is_rate_limited());
        prop_assert!(refused.retry_after_ms().is_some());

        // Advancing past RATE_WINDOW_MS resets the window cleanly.
        let next_window = start_ms.saturating_add(RATE_WINDOW_MS);
        prop_assert_eq!(
            rl.check("share-a", "reader-1", &limits, next_window),
            Ok(())
        );
    }

    #[test]
    fn owner_aggregate_tracker_enforces_budget_and_concurrency(
        max_obj in 5u64..=50,
        max_bytes in 100u64..=2_000,
        max_conc in 1u32..=6,
        now_ms in 1_000u64..=1_000_000,
    ) {
        let limits = OwnerAggregateLimits {
            max_objects_per_window: max_obj,
            max_bytes_per_window: max_bytes,
            window_ms: 60_000,
            max_concurrent_fetches: max_conc,
        };
        let mut tracker = OwnerAggregateTracker::new(limits);

        for _ in 0..max_conc {
            prop_assert_eq!(tracker.begin_fetch("owner-1"), Ok(()));
        }
        prop_assert_eq!(tracker.in_flight_count("owner-1"), max_conc);
        prop_assert_eq!(tracker.remaining_concurrent_fetches("owner-1"), 0);
        prop_assert_eq!(
            tracker.begin_fetch("owner-1"),
            Err(ServingRefusal::OwnerConcurrencyExceeded)
        );

        // Ending more fetches than begun must saturate safely to 0.
        for _ in 0..(max_conc + 2) {
            tracker.end_fetch("owner-1");
        }
        prop_assert_eq!(tracker.in_flight_count("owner-1"), 0);

        // Exact budget charge succeeds; any further nonzero charge fails atomically.
        prop_assert_eq!(tracker.charge("owner-1", max_obj, max_bytes, now_ms), Ok(()));
        prop_assert_eq!(tracker.remaining_budget("owner-1", now_ms), (0, 0));
        prop_assert_eq!(
            tracker.charge("owner-1", 1, 0, now_ms),
            Err(ServingRefusal::OwnerAggregateExceeded)
        );
    }
}

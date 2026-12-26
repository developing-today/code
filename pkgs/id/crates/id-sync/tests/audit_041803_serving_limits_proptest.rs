#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `id_sync::serving_limits` (Refs #5802, #14841).

use id_sync::serving_limits::{
    FetchCap, FetchPage, LimitsError, OwnerAggregateLimits, OwnerAggregateTracker,
    RATE_WINDOW_MS, RateLimiter, ServingGate, ServingRefusal, ShareServingLimits, plan_fetch,
};
use proptest::prelude::*;

fn share_limits_strategy() -> impl Strategy<Value = ShareServingLimits> {
    (1_u64..=32, 1_u64..=2_048, 1_u32..=16).prop_map(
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
    (1_u64..=64, 1_u64..=4_096, 1_u64..=60_000, 1_u32..=8).prop_map(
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
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn effective_limits_clamp_to_platform_ceilings_and_validate_zero(
        owner in proptest::option::of(share_limits_strategy()),
        ceilings in share_limits_strategy(),
    ) {
        let eff = ShareServingLimits::effective(owner.as_ref(), &ceilings);
        prop_assert!(eff.max_objects_per_fetch <= ceilings.max_objects_per_fetch);
        prop_assert!(eff.max_bytes_per_fetch <= ceilings.max_bytes_per_fetch);
        prop_assert!(eff.max_requests_per_minute <= ceilings.max_requests_per_minute);
        prop_assert_eq!(eff.validate(), Ok(()));

        let mut z_obj = eff;
        z_obj.max_objects_per_fetch = 0;
        prop_assert_eq!(z_obj.validate(), Err(LimitsError::Zero("max_objects_per_fetch")));

        let mut z_bytes = eff;
        z_bytes.max_bytes_per_fetch = 0;
        prop_assert_eq!(z_bytes.validate(), Err(LimitsError::Zero("max_bytes_per_fetch")));

        let mut z_rpm = eff;
        z_rpm.max_requests_per_minute = 0;
        prop_assert_eq!(z_rpm.validate(), Err(LimitsError::Zero("max_requests_per_minute")));
    }

    #[test]
    fn plan_fetch_partitions_snapshot_exactly_without_dropping_oversized_objects(
        sizes in prop::collection::vec(0_u64..=4_096, 0..=48),
        limits in share_limits_strategy(),
    ) {
        let mut cursor = 0_u64;
        let mut total_objects = 0_u64;
        let mut total_bytes = 0_u64;
        let expected_bytes: u64 = sizes.iter().copied().fold(0_u64, u64::saturating_add);

        loop {
            let page = plan_fetch(&sizes, cursor, &limits);
            prop_assert_eq!(page.start, cursor);
            prop_assert_eq!(page.end(), cursor.saturating_add(page.objects));
            prop_assert_eq!(page.is_capped(), page.capped_by.is_some());
            prop_assert_eq!(page.is_complete(), page.capped_by.is_none());
            prop_assert_eq!(page.is_empty(), page.objects == 0);

            // Round-trip serde contract with deny_unknown_fields.
            let wire = serde_json::to_string(&page).unwrap();
            let decoded: FetchPage = serde_json::from_str(&wire).unwrap();
            prop_assert_eq!(decoded, page);

            if !sizes.is_empty() && (cursor as usize) < sizes.len() {
                prop_assert!(page.objects >= 1);
            }
            if page.objects > 1 {
                prop_assert!(page.objects <= limits.max_objects_per_fetch);
                prop_assert!(page.bytes <= limits.max_bytes_per_fetch);
            }

            total_objects = total_objects.saturating_add(page.objects);
            total_bytes = total_bytes.saturating_add(page.bytes);

            match (page.capped_by, page.resume_from) {
                (Some(cap), Some(next)) => {
                    prop_assert!(matches!(cap.name(), "objects" | "bytes"));
                    prop_assert_eq!(next, page.end());
                    prop_assert!(next > cursor);
                    cursor = next;
                }
                (None, None) => break,
                _ => prop_assert!(false, "capped_by and resume_from must be set together"),
            }
        }

        prop_assert_eq!(total_objects, sizes.len() as u64);
        prop_assert_eq!(total_bytes, expected_bytes);
    }

    #[test]
    fn rate_limiter_window_admission_headroom_and_prune(
        limits in share_limits_strategy(),
        start_ms in 0_u64..1_000_000,
        offset_ms in 0_u64..RATE_WINDOW_MS,
    ) {
        let mut limiter = RateLimiter::new();
        let now = start_ms.saturating_add(offset_ms);
        prop_assert_eq!(
            limiter.remaining_requests("s1", "r1", &limits, start_ms),
            limits.max_requests_per_minute
        );

        for i in 0..limits.max_requests_per_minute {
            prop_assert_eq!(limiter.check("s1", "r1", &limits, start_ms), Ok(()));
            let expected_rem = limits.max_requests_per_minute - (i + 1);
            prop_assert_eq!(
                limiter.remaining_requests("s1", "r1", &limits, now),
                expected_rem
            );
        }

        let err = limiter.check("s1", "r1", &limits, now).unwrap_err();
        prop_assert!(err.is_rate_limited());
        prop_assert_eq!(err.name(), "rate_limited");
        prop_assert_eq!(
            err.retry_after_ms(),
            Some(start_ms.saturating_add(RATE_WINDOW_MS).saturating_sub(now))
        );
        prop_assert_eq!(limiter.tracked_windows(), 1);

        // Once the window expires, pruning drops the entry and headroom resets.
        let after = start_ms.saturating_add(RATE_WINDOW_MS);
        limiter.prune(after);
        prop_assert_eq!(limiter.tracked_windows(), 0);
        prop_assert_eq!(
            limiter.remaining_requests("s1", "r1", &limits, after),
            limits.max_requests_per_minute
        );
    }

    #[test]
    fn owner_aggregate_tracker_all_or_nothing_and_concurrency_bounds(
        limits in owner_limits_strategy(),
        start_ms in 0_u64..500_000,
        obj_charge in 1_u64..=32,
        byte_charge in 1_u64..=2_048,
    ) {
        prop_assert_eq!(limits.validate(), Ok(()));
        let mut tracker = OwnerAggregateTracker::new(limits);
        prop_assert_eq!(tracker.limits(), &limits);

        // Concurrency accounting up to max_concurrent_fetches.
        for i in 0..limits.max_concurrent_fetches {
            prop_assert_eq!(tracker.begin_fetch("owner-a"), Ok(()));
            prop_assert_eq!(tracker.in_flight_count("owner-a"), i + 1);
            prop_assert_eq!(
                tracker.remaining_concurrent_fetches("owner-a"),
                limits.max_concurrent_fetches - (i + 1)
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

        // All-or-nothing aggregate budget charge.
        let before = tracker.remaining_budget("owner-a", start_ms);
        let res = tracker.charge("owner-a", obj_charge, byte_charge, start_ms);
        if obj_charge <= limits.max_objects_per_window && byte_charge <= limits.max_bytes_per_window {
            prop_assert_eq!(res, Ok(()));
            prop_assert_eq!(
                tracker.remaining_budget("owner-a", start_ms),
                (before.0 - obj_charge, before.1 - byte_charge)
            );
        } else {
            prop_assert_eq!(res, Err(ServingRefusal::OwnerAggregateExceeded));
            prop_assert_eq!(tracker.remaining_budget("owner-a", start_ms), before);
        }
    }

    #[test]
    fn serving_gate_aggregate_refusal_does_not_consume_rate_slot(
        share_limits in share_limits_strategy(),
        start_ms in 0_u64..500_000,
    ) {
        let tight_owner = OwnerAggregateLimits {
            max_objects_per_window: 1,
            max_bytes_per_window: 10,
            window_ms: 60_000,
            max_concurrent_fetches: 2,
        };
        let mut gate = ServingGate::new(tight_owner);

        // Requesting a 20-byte single object exceeds the owner's 10-byte aggregate budget.
        let err = gate
            .serve_fetch("owner-1", "share-1", "reader-1", &[20], 0, &share_limits, start_ms)
            .unwrap_err();
        prop_assert_eq!(err, ServingRefusal::OwnerAggregateExceeded);
        prop_assert_eq!(err.name(), "owner_aggregate_exceeded");
        prop_assert_eq!(err.retry_after_ms(), None);

        // Rate slot must remain completely untouched after aggregate refusal.
        prop_assert_eq!(
            gate.remaining_requests("share-1", "reader-1", &share_limits, start_ms),
            share_limits.max_requests_per_minute
        );

        // A smaller 5-byte fetch succeeds and consumes exactly 1 rate slot + (1, 5) owner budget.
        let page = gate
            .serve_fetch("owner-1", "share-1", "reader-1", &[5], 0, &share_limits, start_ms)
            .unwrap();
        prop_assert_eq!(page.objects, 1);
        prop_assert_eq!(page.bytes, 5);
        prop_assert_eq!(
            gate.remaining_requests("share-1", "reader-1", &share_limits, start_ms),
            share_limits.max_requests_per_minute - 1
        );
        prop_assert_eq!(gate.owner_remaining_budget("owner-1", start_ms), (0, 5));
        prop_assert_eq!(gate.tracked_rate_windows(), 1);
        prop_assert_eq!(gate.tracked_owner_windows(), 1);
    }

    #[test]
    fn serving_refusal_serde_round_trip_and_unknown_field_rejection(
        retry_after_ms in any::<u64>(),
    ) {
        let cases = [
            ServingRefusal::RateLimited { retry_after_ms },
            ServingRefusal::OwnerAggregateExceeded,
            ServingRefusal::OwnerConcurrencyExceeded,
        ];
        for refusal in cases {
            let json = serde_json::to_string(&refusal).unwrap();
            let decoded: ServingRefusal = serde_json::from_str(&json).unwrap();
            prop_assert_eq!(decoded, refusal);
        }
        let bad = r#"{"max_objects_per_fetch":1,"max_bytes_per_fetch":1,"max_requests_per_minute":1,"extra":true}"#;
        prop_assert!(serde_json::from_str::<ShareServingLimits>(bad).is_err());
        let bad_cap = serde_json::to_string(&FetchCap::Objects).unwrap();
        prop_assert_eq!(bad_cap, "\"objects\"");
    }
}

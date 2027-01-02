//! Property-based tests for `id_sync::serving_limits`.
//!
//! Covers `ShareServingLimits::effective` clamping and zero-field validation,
//! exact snapshot partitioning via `plan_fetch`, fixed-window `RateLimiter`
//! enforcement/rollover, and `OwnerAggregateTracker` atomic charging and
//! concurrency bounds.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::serving_limits::{
    DEFAULT_MAX_BYTES_PER_FETCH, DEFAULT_MAX_OBJECTS_PER_FETCH, DEFAULT_MAX_REQUESTS_PER_MINUTE,
    FetchCap, LimitsError, OwnerAggregateLimits, OwnerAggregateTracker, RATE_WINDOW_MS,
    RateLimiter, ServingRefusal, ShareServingLimits, plan_fetch,
};
use proptest::prelude::*;

#[test]
fn defaults_and_wire_names_are_stable() {
    let d = ShareServingLimits::v1_defaults();
    assert_eq!(d.max_objects_per_fetch, DEFAULT_MAX_OBJECTS_PER_FETCH);
    assert_eq!(d.max_bytes_per_fetch, DEFAULT_MAX_BYTES_PER_FETCH);
    assert_eq!(d.max_requests_per_minute, DEFAULT_MAX_REQUESTS_PER_MINUTE);
    assert!(d.validate().is_ok());

    assert_eq!(FetchCap::Objects.name(), "objects");
    assert_eq!(FetchCap::Bytes.name(), "bytes");
    assert_eq!(
        ServingRefusal::RateLimited { retry_after_ms: 1 }.name(),
        "rate_limited"
    );
    assert_eq!(
        ServingRefusal::OwnerAggregateExceeded.name(),
        "owner_aggregate_exceeded"
    );
    assert_eq!(
        ServingRefusal::OwnerConcurrencyExceeded.name(),
        "owner_concurrency_exceeded"
    );
}

proptest! {
    #[test]
    fn effective_clamps_to_platform_ceilings_and_validate_rejects_zero(
        owner_objs in 0u64..=20_000u64,
        owner_bytes in 0u64..=200_000_000u64,
        owner_rpm in 0u32..=120u32,
        ceil_objs in 1u64..=20_000u64,
        ceil_bytes in 1u64..=200_000_000u64,
        ceil_rpm in 1u32..=120u32,
    ) {
        let owner = ShareServingLimits {
            max_objects_per_fetch: owner_objs,
            max_bytes_per_fetch: owner_bytes,
            max_requests_per_minute: owner_rpm,
        };
        let ceiling = ShareServingLimits {
            max_objects_per_fetch: ceil_objs,
            max_bytes_per_fetch: ceil_bytes,
            max_requests_per_minute: ceil_rpm,
        };

        let eff = ShareServingLimits::effective(Some(&owner), &ceiling);
        prop_assert!(eff.max_objects_per_fetch <= ceiling.max_objects_per_fetch);
        prop_assert!(eff.max_bytes_per_fetch <= ceiling.max_bytes_per_fetch);
        prop_assert!(eff.max_requests_per_minute <= ceiling.max_requests_per_minute);

        let expected_err = if owner_objs == 0 {
            Err(LimitsError::Zero("max_objects_per_fetch"))
        } else if owner_bytes == 0 {
            Err(LimitsError::Zero("max_bytes_per_fetch"))
        } else if owner_rpm == 0 {
            Err(LimitsError::Zero("max_requests_per_minute"))
        } else {
            Ok(())
        };
        prop_assert_eq!(owner.validate(), expected_err);
    }

    #[test]
    fn plan_fetch_partitions_snapshot_exactly(
        object_sizes in prop::collection::vec(0u64..=5_000u64, 0..=40),
        max_objects in 1u64..=10u64,
        max_bytes in 1u64..=4_000u64,
    ) {
        let limits = ShareServingLimits {
            max_objects_per_fetch: max_objects,
            max_bytes_per_fetch: max_bytes,
            max_requests_per_minute: 60,
        };

        let mut from = 0u64;
        let mut total_objs = 0u64;
        let mut total_bytes = 0u128;
        let expected_bytes: u128 = object_sizes.iter().copied().map(u128::from).sum();
        let mut pages = 0usize;

        loop {
            let page = plan_fetch(&object_sizes, from, &limits);
            prop_assert_eq!(page.start, from);
            prop_assert_eq!(page.capped_by.is_some(), page.resume_from.is_some());

            if !object_sizes.is_empty() {
                prop_assert!(page.objects >= 1);
            }
            if page.objects > 1 {
                prop_assert!(page.objects <= max_objects);
                prop_assert!(page.bytes <= max_bytes);
            }

            total_objs += page.objects;
            total_bytes += u128::from(page.bytes);
            pages += 1;
            prop_assert!(pages <= object_sizes.len() + 1);

            match page.resume_from {
                Some(next) => {
                    prop_assert_eq!(next, page.start + page.objects);
                    from = next;
                }
                None => break,
            }
        }

        prop_assert_eq!(total_objs, u64::try_from(object_sizes.len()).unwrap());
        prop_assert_eq!(total_bytes, expected_bytes);
    }

    #[test]
    fn rate_limiter_enforces_cap_and_rolls_window(
        max_rpm in 1u32..=12u32,
        start_ms in 0u64..=(u64::MAX - RATE_WINDOW_MS * 3),
        offset_ms in 0u64..RATE_WINDOW_MS,
    ) {
        let limits = ShareServingLimits {
            max_objects_per_fetch: 100,
            max_bytes_per_fetch: 100_000,
            max_requests_per_minute: max_rpm,
        };
        let mut limiter = RateLimiter::new();

        for _ in 0..max_rpm {
            prop_assert_eq!(limiter.check("share-a", "reader-1", &limits, start_ms), Ok(()));
        }

        // Next request inside the same window is refused with exact retry_after_ms.
        let probe_ms = start_ms + offset_ms;
        let expected_retry = (start_ms + RATE_WINDOW_MS) - probe_ms;
        prop_assert_eq!(
            limiter.check("share-a", "reader-1", &limits, probe_ms),
            Err(ServingRefusal::RateLimited {
                retry_after_ms: expected_retry,
            })
        );

        // Different reader on the same share is unaffected.
        prop_assert_eq!(limiter.check("share-a", "reader-2", &limits, probe_ms), Ok(()));

        // After the window expires, pruning and checking admit again.
        let next_window = start_ms + RATE_WINDOW_MS;
        limiter.prune(next_window);
        prop_assert_eq!(limiter.check("share-a", "reader-1", &limits, next_window), Ok(()));
    }

    #[test]
    fn owner_aggregate_tracker_charges_atomically_and_bounds_concurrency(
        max_objs in 1u64..=50u64,
        max_bytes in 1u64..=10_000u64,
        window_ms in 100u64..=60_000u64,
        max_conc in 1u32..=8u32,
        start_ms in 0u64..=1_000_000u64,
    ) {
        let limits = OwnerAggregateLimits {
            max_objects_per_window: max_objs,
            max_bytes_per_window: max_bytes,
            window_ms,
            max_concurrent_fetches: max_conc,
        };
        prop_assert!(limits.validate().is_ok());

        let mut tracker = OwnerAggregateTracker::new(limits);
        prop_assert_eq!(tracker.limits(), &limits);

        // Over-ceiling charge is refused atomically without consuming budget.
        prop_assert_eq!(
            tracker.charge("owner-1", max_objs + 1, 0, start_ms),
            Err(ServingRefusal::OwnerAggregateExceeded)
        );
        prop_assert_eq!(
            tracker.charge("owner-1", 0, max_bytes + 1, start_ms),
            Err(ServingRefusal::OwnerAggregateExceeded)
        );
        // Full budget is still available after refused charges.
        prop_assert_eq!(tracker.charge("owner-1", max_objs, max_bytes, start_ms), Ok(()));
        // Any additional non-zero charge in the same window is refused.
        prop_assert_eq!(
            tracker.charge("owner-1", 1, 0, start_ms + window_ms - 1),
            Err(ServingRefusal::OwnerAggregateExceeded)
        );
        // Next window resets the aggregate budget.
        prop_assert_eq!(
            tracker.charge("owner-1", max_objs, max_bytes, start_ms + window_ms),
            Ok(())
        );

        // Concurrency ceiling allows exactly max_conc in-flight fetches.
        for _ in 0..max_conc {
            prop_assert_eq!(tracker.begin_fetch("owner-1"), Ok(()));
        }
        prop_assert_eq!(
            tracker.begin_fetch("owner-1"),
            Err(ServingRefusal::OwnerConcurrencyExceeded)
        );
        tracker.end_fetch("owner-1");
        prop_assert_eq!(tracker.begin_fetch("owner-1"), Ok(()));
        for _ in 0..=max_conc {
            tracker.end_fetch("owner-1");
        }
        tracker.prune(start_ms + window_ms * 2);
    }
}

// ---- Divergent union (r47): `id-sync-audit-serving-limits-proptests-20261222-190429-v1` ----
// Main's version above is retained verbatim; the patch-only tests below
// are union-merged from the Drive patch post-image (divergent-r47-under80.json
// merge-candidate). ServingGate::serve_fetch refusal-atomicity test added (plus patch's effective/plan_fetch/rate/owner variants); helper renamed div_*; `as u64` cast replaced with try_from.

use id_sync::serving_limits::ServingGate;

fn div_arb_valid_share_limits() -> impl Strategy<Value = ShareServingLimits> {
    (1u64..=64, 1u64..=4_096, 1u32..=32).prop_map(
        |(max_objects_per_fetch, max_bytes_per_fetch, max_requests_per_minute)| {
            ShareServingLimits {
                max_objects_per_fetch,
                max_bytes_per_fetch,
                max_requests_per_minute,
            }
        },
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn effective_limits_never_exceed_platform_ceilings(
        owner in div_arb_valid_share_limits(),
        ceiling in div_arb_valid_share_limits(),
    ) {
        let eff = ShareServingLimits::effective(Some(&owner), &ceiling);
        prop_assert!(eff.max_objects_per_fetch <= ceiling.max_objects_per_fetch);
        prop_assert!(eff.max_bytes_per_fetch <= ceiling.max_bytes_per_fetch);
        prop_assert!(eff.max_requests_per_minute <= ceiling.max_requests_per_minute);
        prop_assert!(eff.max_objects_per_fetch <= owner.max_objects_per_fetch);
        prop_assert!(eff.max_bytes_per_fetch <= owner.max_bytes_per_fetch);
        prop_assert!(eff.max_requests_per_minute <= owner.max_requests_per_minute);
        prop_assert!(eff.validate().is_ok());

        let none_eff = ShareServingLimits::effective(None, &ceiling);
        prop_assert_eq!(none_eff, ceiling);
    }

    #[test]
    fn plan_fetch_paginates_entire_slice_without_loss_or_overlap(
        sizes in prop::collection::vec(0u64..=2_048, 0..48),
        limits in div_arb_valid_share_limits(),
    ) {
        let mut cursor = 0u64;
        let mut total_objects = 0u64;
        let mut total_bytes = 0u64;
        let mut steps = 0usize;

        loop {
            let page = plan_fetch(&sizes, cursor, &limits);
            prop_assert_eq!(page.start, cursor);
            if page.objects > 1 {
                prop_assert!(page.objects <= limits.max_objects_per_fetch);
                prop_assert!(page.bytes <= limits.max_bytes_per_fetch);
            }
            total_objects += page.objects;
            total_bytes = total_bytes.saturating_add(page.bytes);
            steps += 1;
            prop_assert!(steps <= sizes.len() + 1, "pagination must terminate");

            match page.resume_from {
                Some(next) => {
                    prop_assert!(next > cursor, "resume cursor must strictly advance");
                    prop_assert!(page.capped_by.is_some());
                    cursor = next;
                }
                None => {
                    prop_assert!(page.capped_by.is_none());
                    break;
                }
            }
        }

        prop_assert_eq!(total_objects, u64::try_from(sizes.len()).unwrap());
        let expected_bytes = sizes.iter().copied().fold(0u64, u64::saturating_add);
        prop_assert_eq!(total_bytes, expected_bytes);
    }

    #[test]
    fn rate_limiter_enforces_exact_rpm_and_resets_after_window(
        rpm in 1u32..=12,
        start_ms in 0u64..1_000_000u64,
        offset_ms in 0u64..RATE_WINDOW_MS,
    ) {
        let limits = ShareServingLimits {
            max_objects_per_fetch: 10,
            max_bytes_per_fetch: 10_000,
            max_requests_per_minute: rpm,
        };
        let mut rl = RateLimiter::new();
        for _ in 0..rpm {
            prop_assert!(rl.check("share-a", "reader-1", &limits, start_ms).is_ok());
        }
        let check_at = start_ms.saturating_add(offset_ms);
        let refused = rl.check("share-a", "reader-1", &limits, check_at);
        let rate_limited = matches!(refused, Err(ServingRefusal::RateLimited { .. }));
        prop_assert!(rate_limited);

        // Once the window rolls over, requests succeed again.
        let next_window = start_ms.saturating_add(RATE_WINDOW_MS);
        prop_assert!(rl.check("share-a", "reader-1", &limits, next_window).is_ok());
    }

    #[test]
    fn owner_aggregate_concurrency_and_budget_invariants(
        max_conc in 1u32..=6,
        max_objs in 1u64..=20,
        max_bytes in 100u64..=5_000,
        now_ms in 1_000u64..500_000u64,
    ) {
        let limits = OwnerAggregateLimits {
            max_objects_per_window: max_objs,
            max_bytes_per_window: max_bytes,
            window_ms: 60_000,
            max_concurrent_fetches: max_conc,
        };
        prop_assert!(limits.validate().is_ok());
        let mut tracker = OwnerAggregateTracker::new(limits);

        for _ in 0..max_conc {
            prop_assert!(tracker.begin_fetch("owner-1").is_ok());
        }
        prop_assert_eq!(
            tracker.begin_fetch("owner-1"),
            Err(ServingRefusal::OwnerConcurrencyExceeded)
        );
        tracker.end_fetch("owner-1");
        prop_assert!(tracker.begin_fetch("owner-1").is_ok());

        // Over-budget charge is rejected atomically without consuming budget.
        prop_assert_eq!(
            tracker.charge("owner-1", max_objs + 1, 1, now_ms),
            Err(ServingRefusal::OwnerAggregateExceeded)
        );
        prop_assert!(tracker.charge("owner-1", max_objs, max_bytes, now_ms).is_ok());
    }

    #[test]
    fn serving_gate_aggregate_refusal_does_not_burn_reader_rate_slot(
        now_ms in 1_000u64..500_000u64,
    ) {
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 1,
            max_bytes_per_window: 50,
            window_ms: 60_000,
            max_concurrent_fetches: 2,
        };
        let share_limits = ShareServingLimits {
            max_objects_per_fetch: 5,
            max_bytes_per_fetch: 500,
            max_requests_per_minute: 1,
        };
        let mut gate = ServingGate::new(owner_limits);

        // First fetch exceeds owner byte budget (100 > 50) -> refused.
        let refused = gate.serve_fetch(
            "owner-a",
            "share-a",
            "reader-a",
            &[100],
            0,
            &share_limits,
            now_ms,
        );
        prop_assert_eq!(refused, Err(ServingRefusal::OwnerAggregateExceeded));

        // Reader's single rate slot must still be available for an in-budget fetch.
        let ok_page = gate
            .serve_fetch(
                "owner-a",
                "share-a",
                "reader-a",
                &[25],
                0,
                &share_limits,
                now_ms,
            )
            .expect("reader rate slot must remain intact after aggregate refusal");
        prop_assert_eq!(ok_page.objects, 1);
        prop_assert_eq!(ok_page.bytes, 25);
        prop_assert_eq!(FetchCap::Objects.name(), "objects");
        prop_assert_eq!(FetchCap::Bytes.name(), "bytes");
    }
}

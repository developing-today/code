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

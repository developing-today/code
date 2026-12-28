//! Property-based tests for `id_sync::serving_limits`.
//!
//! Covers `ShareServingLimits::effective` ceiling clamping, `validate`
//! error naming, exact `plan_fetch` snapshot partitioning, `RateLimiter`
//! window admission/refusal/prune behavior, and JSON round-trips.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::serving_limits::{
    DEFAULT_MAX_BYTES_PER_FETCH, DEFAULT_MAX_OBJECTS_PER_FETCH, DEFAULT_MAX_REQUESTS_PER_MINUTE,
    FetchCap, FetchPage, LimitsError, OwnerAggregateLimits, RATE_WINDOW_MS, RateLimiter,
    ServingRefusal, ShareServingLimits, plan_fetch,
};
use proptest::prelude::*;

#[test]
fn v1_defaults_match_constants_and_validate() {
    let defaults = ShareServingLimits::v1_defaults();
    assert_eq!(
        defaults.max_objects_per_fetch,
        DEFAULT_MAX_OBJECTS_PER_FETCH
    );
    assert_eq!(defaults.max_bytes_per_fetch, DEFAULT_MAX_BYTES_PER_FETCH);
    assert_eq!(
        defaults.max_requests_per_minute,
        DEFAULT_MAX_REQUESTS_PER_MINUTE
    );
    assert_eq!(defaults.validate(), Ok(()));
    assert_eq!(FetchCap::Objects.name(), "objects");
    assert_eq!(FetchCap::Bytes.name(), "bytes");
    assert_eq!(
        ServingRefusal::OwnerAggregateExceeded.name(),
        "owner_aggregate_exceeded"
    );
    assert_eq!(
        ServingRefusal::OwnerConcurrencyExceeded.name(),
        "owner_concurrency_exceeded"
    );
    assert_eq!(
        ServingRefusal::OwnerAggregateExceeded.retry_after_ms(),
        None
    );
}

proptest! {
    #[test]
    fn effective_clamps_to_platform_ceilings_and_json_round_trips(
        owner_objs in any::<u64>(),
        owner_bytes in any::<u64>(),
        owner_rpm in any::<u32>(),
        ceil_objs in any::<u64>(),
        ceil_bytes in any::<u64>(),
        ceil_rpm in any::<u32>(),
        has_owner in any::<bool>(),
    ) {
        let owner = ShareServingLimits {
            max_objects_per_fetch: owner_objs,
            max_bytes_per_fetch: owner_bytes,
            max_requests_per_minute: owner_rpm,
        };
        let ceilings = ShareServingLimits {
            max_objects_per_fetch: ceil_objs,
            max_bytes_per_fetch: ceil_bytes,
            max_requests_per_minute: ceil_rpm,
        };
        let eff = ShareServingLimits::effective(
            if has_owner { Some(&owner) } else { None },
            &ceilings,
        );
        prop_assert!(eff.max_objects_per_fetch <= ceilings.max_objects_per_fetch);
        prop_assert!(eff.max_bytes_per_fetch <= ceilings.max_bytes_per_fetch);
        prop_assert!(eff.max_requests_per_minute <= ceilings.max_requests_per_minute);

        let base = if has_owner {
            owner
        } else {
            ShareServingLimits::v1_defaults()
        };
        prop_assert!(eff.max_objects_per_fetch <= base.max_objects_per_fetch);
        prop_assert!(eff.max_bytes_per_fetch <= base.max_bytes_per_fetch);
        prop_assert!(eff.max_requests_per_minute <= base.max_requests_per_minute);

        let encoded = serde_json::to_string(&eff).unwrap();
        let decoded: ShareServingLimits = serde_json::from_str(&encoded).unwrap();
        prop_assert_eq!(decoded, eff);
    }

    #[test]
    fn validate_reports_first_zero_field(
        max_objects in 0u64..4,
        max_bytes in 0u64..4,
        window_ms in 0u64..4,
        max_concurrent in 0u32..4,
    ) {
        let limits = OwnerAggregateLimits {
            max_objects_per_window: max_objects,
            max_bytes_per_window: max_bytes,
            window_ms,
            max_concurrent_fetches: max_concurrent,
        };
        let expected = if max_objects == 0 {
            Err(LimitsError::Zero("max_objects_per_window"))
        } else if max_bytes == 0 {
            Err(LimitsError::Zero("max_bytes_per_window"))
        } else if window_ms == 0 {
            Err(LimitsError::Zero("window_ms"))
        } else if max_concurrent == 0 {
            Err(LimitsError::Zero("max_concurrent_fetches"))
        } else {
            Ok(())
        };
        prop_assert_eq!(limits.validate(), expected);
    }

    #[test]
    fn plan_fetch_partitions_snapshot_exactly_without_dropping_or_looping(
        sizes in prop::collection::vec(0u64..10_000, 0..64),
        max_objects in 1u64..16,
        max_bytes in 1u64..20_000,
    ) {
        let limits = ShareServingLimits {
            max_objects_per_fetch: max_objects,
            max_bytes_per_fetch: max_bytes,
            max_requests_per_minute: 60,
        };

        let mut cursor = 0u64;
        let mut total_objects = 0u64;
        let mut total_bytes = 0u64;

        loop {
            let page: FetchPage = plan_fetch(&sizes, cursor, &limits);
            prop_assert_eq!(page.start, cursor);
            prop_assert_eq!(page.is_capped(), page.capped_by.is_some());
            prop_assert_eq!(page.is_complete(), !page.is_capped());
            prop_assert_eq!(page.is_empty(), page.objects == 0);
            prop_assert_eq!(page.end(), page.start.saturating_add(page.objects));

            // JSON round-trip for FetchPage.
            let encoded = serde_json::to_string(&page).unwrap();
            let decoded: FetchPage = serde_json::from_str(&encoded).unwrap();
            prop_assert_eq!(decoded, page);

            total_objects = total_objects.saturating_add(page.objects);
            total_bytes = total_bytes.saturating_add(page.bytes);

            if let Some(next) = page.resume_from {
                prop_assert!(page.is_capped());
                prop_assert!(page.objects >= 1);
                prop_assert_eq!(next, page.end());
                prop_assert!(next > cursor);
                cursor = next;
            } else {
                prop_assert!(page.is_complete());
                break;
            }
        }

        let expected_objects = u64::try_from(sizes.len()).unwrap();
        let expected_bytes = sizes.iter().copied().fold(0u64, u64::saturating_add);
        prop_assert_eq!(total_objects, expected_objects);
        prop_assert_eq!(total_bytes, expected_bytes);
    }

    #[test]
    fn rate_limiter_enforces_fixed_window_and_prunes_cleanly(
        rpm in 1u32..16,
        t0 in 0u64..u64::MAX / 2,
        offset in 0u64..RATE_WINDOW_MS,
    ) {
        let limits = ShareServingLimits {
            max_objects_per_fetch: 100,
            max_bytes_per_fetch: 100_000,
            max_requests_per_minute: rpm,
        };
        let mut limiter = RateLimiter::new();

        for _ in 0..rpm {
            prop_assert_eq!(limiter.check("share-a", "reader-1", &limits, t0), Ok(()));
        }
        prop_assert_eq!(limiter.tracked_windows(), 1);

        let check_at = t0 + offset;
        let refusal = limiter
            .check("share-a", "reader-1", &limits, check_at)
            .unwrap_err();
        prop_assert!(refusal.is_rate_limited());
        prop_assert_eq!(refusal.name(), "rate_limited");
        prop_assert_eq!(
            refusal.retry_after_ms(),
            Some(t0 + RATE_WINDOW_MS - check_at)
        );

        // Once the window expires, pruning drops the window and admission resumes.
        let expired_at = t0 + RATE_WINDOW_MS;
        limiter.prune(expired_at);
        prop_assert_eq!(limiter.tracked_windows(), 0);
        prop_assert_eq!(
            limiter.check("share-a", "reader-1", &limits, expired_at),
            Ok(())
        );
    }
}

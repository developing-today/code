//! Property-based integration tests for `id_sync::serving_limits`
//! clamping, validation, exact snapshot pagination, rate-limit windows,
//! and wire vocabulary round-trips (Refs #5802).

use id_sync::serving_limits::{
    DEFAULT_MAX_BYTES_PER_FETCH, DEFAULT_MAX_OBJECTS_PER_FETCH, DEFAULT_MAX_REQUESTS_PER_MINUTE,
    FetchCap, FetchPage, LimitsError, OwnerAggregateLimits, RATE_WINDOW_MS, RateLimiter,
    ServingRefusal, ShareServingLimits, plan_fetch,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn share_limits_effective_clamps_to_ceilings_and_is_idempotent(
        owner_obj in 1_u64..100_000,
        owner_bytes in 1_u64..1_000_000_000,
        owner_rpm in 1_u32..1_000,
        ceil_obj in 1_u64..100_000,
        ceil_bytes in 1_u64..1_000_000_000,
        ceil_rpm in 1_u32..1_000,
    ) {
        let defaults = ShareServingLimits::v1_defaults();
        prop_assert_eq!(defaults.max_objects_per_fetch, DEFAULT_MAX_OBJECTS_PER_FETCH);
        prop_assert_eq!(defaults.max_bytes_per_fetch, DEFAULT_MAX_BYTES_PER_FETCH);
        prop_assert_eq!(defaults.max_requests_per_minute, DEFAULT_MAX_REQUESTS_PER_MINUTE);
        prop_assert_eq!(defaults.validate(), Ok(()));

        let owner = ShareServingLimits {
            max_objects_per_fetch: owner_obj,
            max_bytes_per_fetch: owner_bytes,
            max_requests_per_minute: owner_rpm,
        };
        let ceiling = ShareServingLimits {
            max_objects_per_fetch: ceil_obj,
            max_bytes_per_fetch: ceil_bytes,
            max_requests_per_minute: ceil_rpm,
        };

        let eff = ShareServingLimits::effective(Some(&owner), &ceiling);
        prop_assert!(eff.max_objects_per_fetch <= ceiling.max_objects_per_fetch);
        prop_assert!(eff.max_bytes_per_fetch <= ceiling.max_bytes_per_fetch);
        prop_assert!(eff.max_requests_per_minute <= ceiling.max_requests_per_minute);
        prop_assert_eq!(eff.max_objects_per_fetch, owner_obj.min(ceil_obj));
        prop_assert_eq!(eff.max_bytes_per_fetch, owner_bytes.min(ceil_bytes));
        prop_assert_eq!(eff.max_requests_per_minute, owner_rpm.min(ceil_rpm));
        prop_assert_eq!(ShareServingLimits::effective(Some(&eff), &ceiling), eff);
        prop_assert_eq!(eff.validate(), Ok(()));

        let default_eff = ShareServingLimits::effective(None, &ceiling);
        prop_assert!(default_eff.max_objects_per_fetch <= ceiling.max_objects_per_fetch);
        prop_assert!(default_eff.max_bytes_per_fetch <= ceiling.max_bytes_per_fetch);
        prop_assert!(default_eff.max_requests_per_minute <= ceiling.max_requests_per_minute);
    }

    #[test]
    fn limits_validate_rejects_every_zero_field_by_name(
        max_obj in 1_u64..10_000,
        max_bytes in 1_u64..10_000,
        max_rpm in 1_u32..500,
        window_ms in 1_u64..120_000,
        max_conc in 1_u32..100,
    ) {
        prop_assert_eq!(
            (ShareServingLimits {
                max_objects_per_fetch: 0,
                max_bytes_per_fetch: max_bytes,
                max_requests_per_minute: max_rpm,
            }).validate(),
            Err(LimitsError::Zero("max_objects_per_fetch"))
        );
        prop_assert_eq!(
            (ShareServingLimits {
                max_objects_per_fetch: max_obj,
                max_bytes_per_fetch: 0,
                max_requests_per_minute: max_rpm,
            }).validate(),
            Err(LimitsError::Zero("max_bytes_per_fetch"))
        );
        prop_assert_eq!(
            (ShareServingLimits {
                max_objects_per_fetch: max_obj,
                max_bytes_per_fetch: max_bytes,
                max_requests_per_minute: 0,
            }).validate(),
            Err(LimitsError::Zero("max_requests_per_minute"))
        );

        let valid_owner = OwnerAggregateLimits {
            max_objects_per_window: max_obj,
            max_bytes_per_window: max_bytes,
            window_ms,
            max_concurrent_fetches: max_conc,
        };
        prop_assert_eq!(valid_owner.validate(), Ok(()));
        prop_assert_eq!(
            (OwnerAggregateLimits { max_objects_per_window: 0, ..valid_owner }).validate(),
            Err(LimitsError::Zero("max_objects_per_window"))
        );
        prop_assert_eq!(
            (OwnerAggregateLimits { max_bytes_per_window: 0, ..valid_owner }).validate(),
            Err(LimitsError::Zero("max_bytes_per_window"))
        );
        prop_assert_eq!(
            (OwnerAggregateLimits { window_ms: 0, ..valid_owner }).validate(),
            Err(LimitsError::Zero("window_ms"))
        );
        prop_assert_eq!(
            (OwnerAggregateLimits { max_concurrent_fetches: 0, ..valid_owner }).validate(),
            Err(LimitsError::Zero("max_concurrent_fetches"))
        );
    }

    #[test]
    fn plan_fetch_partitions_snapshot_exactly_and_never_drops_oversized_objects(
        sizes in prop::collection::vec(0_u64..10_000, 0..40),
        max_objects in 1_u64..10,
        max_bytes in 1_u64..5_000,
    ) {
        let limits = ShareServingLimits {
            max_objects_per_fetch: max_objects,
            max_bytes_per_fetch: max_bytes,
            max_requests_per_minute: 60,
        };

        let mut cursor = 0_u64;
        let mut total_objects = 0_u64;
        let mut total_bytes = 0_u64;
        let mut pages = 0_usize;

        loop {
            let page = plan_fetch(&sizes, cursor, &limits);
            pages += 1;
            prop_assert!(pages <= sizes.len() + 1);
            prop_assert_eq!(page.start, cursor);
            prop_assert_eq!(page.end(), cursor.saturating_add(page.objects));
            prop_assert_eq!(page.is_capped(), page.capped_by.is_some());
            prop_assert_eq!(page.is_complete(), !page.is_capped());
            prop_assert_eq!(page.is_empty(), page.objects == 0);
            prop_assert_eq!(page.capped_by.is_some(), page.resume_from.is_some());

            total_objects = total_objects.saturating_add(page.objects);
            total_bytes = total_bytes.saturating_add(page.bytes);

            if let Some(next_cursor) = page.resume_from {
                prop_assert!(page.objects >= 1);
                prop_assert_eq!(next_cursor, page.end());
                cursor = next_cursor;
            } else {
                break;
            }
        }

        let expected_objects = u64::try_from(sizes.len())
            .map_err(|err| TestCaseError::fail(format!("len conversion failed: {err}")))?;
        let expected_bytes = sizes.iter().copied().fold(0_u64, u64::saturating_add);
        prop_assert_eq!(total_objects, expected_objects);
        prop_assert_eq!(total_bytes, expected_bytes);
    }

    #[test]
    fn rate_limiter_enforces_exact_quota_and_reopens_after_window(
        share in "[a-z0-9_-]{1,16}",
        reader in "[a-z0-9._-]{1,16}",
        quota in 1_u32..=12,
        start_ms in 0_u64..10_000_000,
    ) {
        let limits = ShareServingLimits {
            max_objects_per_fetch: 100,
            max_bytes_per_fetch: 100_000,
            max_requests_per_minute: quota,
        };
        let mut limiter = RateLimiter::new();

        for _ in 0..quota {
            prop_assert_eq!(limiter.check(&share, &reader, &limits, start_ms), Ok(()));
        }

        let refused = limiter.check(&share, &reader, &limits, start_ms);
        prop_assert_eq!(
            refused,
            Err(ServingRefusal::RateLimited {
                retry_after_ms: RATE_WINDOW_MS,
            })
        );
        if let Err(err) = refused {
            prop_assert!(err.is_rate_limited());
            prop_assert_eq!(err.name(), "rate_limited");
            prop_assert_eq!(err.retry_after_ms(), Some(RATE_WINDOW_MS));
        }

        let next_window = start_ms.saturating_add(RATE_WINDOW_MS);
        prop_assert_eq!(limiter.check(&share, &reader, &limits, next_window), Ok(()));
    }

    #[test]
    fn wire_types_json_roundtrip_and_names_are_stable(
        start in any::<u64>(),
        objects in any::<u64>(),
        bytes in any::<u64>(),
        retry_after_ms in any::<u64>(),
        capped in any::<bool>(),
        cap_bytes in any::<bool>(),
    ) {
        prop_assert_eq!(FetchCap::Objects.name(), "objects");
        prop_assert_eq!(FetchCap::Bytes.name(), "bytes");
        prop_assert_eq!(ServingRefusal::OwnerAggregateExceeded.name(), "owner_aggregate_exceeded");
        prop_assert_eq!(ServingRefusal::OwnerConcurrencyExceeded.name(), "owner_concurrency_exceeded");
        prop_assert_eq!(ServingRefusal::OwnerAggregateExceeded.retry_after_ms(), None);
        prop_assert!(!ServingRefusal::OwnerConcurrencyExceeded.is_rate_limited());

        let page = FetchPage {
            start,
            objects,
            bytes,
            capped_by: if capped {
                Some(if cap_bytes { FetchCap::Bytes } else { FetchCap::Objects })
            } else {
                None
            },
            resume_from: if capped { Some(start.saturating_add(objects)) } else { None },
        };
        let encoded_page = serde_json::to_string(&page)
            .map_err(|err| TestCaseError::fail(format!("FetchPage serialize failed: {err}")))?;
        let decoded_page: FetchPage = serde_json::from_str(&encoded_page)
            .map_err(|err| TestCaseError::fail(format!("FetchPage deserialize failed: {err}")))?;
        prop_assert_eq!(decoded_page, page);

        let refusal = ServingRefusal::RateLimited { retry_after_ms };
        let encoded_refusal = serde_json::to_string(&refusal)
            .map_err(|err| TestCaseError::fail(format!("ServingRefusal serialize failed: {err}")))?;
        let decoded_refusal: ServingRefusal = serde_json::from_str(&encoded_refusal)
            .map_err(|err| TestCaseError::fail(format!("ServingRefusal deserialize failed: {err}")))?;
        prop_assert_eq!(decoded_refusal, refusal);
    }
}

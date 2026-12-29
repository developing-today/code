//! Property-based tests for `id_sync::serving_limits` clamping, validation,
//! exact fetch-page partitioning, and `FetchPage` JSON round-trips.

use id_sync::serving_limits::{
    FetchPage, OwnerAggregateLimits, ShareServingLimits, plan_fetch,
};
use proptest::prelude::*;

fn arb_share_limits() -> impl Strategy<Value = ShareServingLimits> {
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

fn arb_positive_share_limits() -> impl Strategy<Value = ShareServingLimits> {
    (1_u64..=16_u64, 1_u64..=2048_u64, 1_u32..=120_u32).prop_map(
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

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn share_limits_effective_clamps_to_both_owner_and_platform_ceilings(
        owner in proptest::option::of(arb_share_limits()),
        ceilings in arb_share_limits(),
    ) {
        let eff = ShareServingLimits::effective(owner.as_ref(), &ceilings);
        prop_assert!(eff.max_objects_per_fetch <= ceilings.max_objects_per_fetch);
        prop_assert!(eff.max_bytes_per_fetch <= ceilings.max_bytes_per_fetch);
        prop_assert!(eff.max_requests_per_minute <= ceilings.max_requests_per_minute);

        let base = owner.unwrap_or_else(ShareServingLimits::v1_defaults);
        prop_assert!(eff.max_objects_per_fetch <= base.max_objects_per_fetch);
        prop_assert!(eff.max_bytes_per_fetch <= base.max_bytes_per_fetch);
        prop_assert!(eff.max_requests_per_minute <= base.max_requests_per_minute);

        let expected_ok = eff.max_objects_per_fetch > 0
            && eff.max_bytes_per_fetch > 0
            && eff.max_requests_per_minute > 0;
        prop_assert_eq!(eff.validate().is_ok(), expected_ok);
    }

    #[test]
    fn owner_aggregate_limits_validate_requires_all_positive_fields(
        limits in arb_owner_limits(),
    ) {
        let expected_ok = limits.max_objects_per_window > 0
            && limits.max_bytes_per_window > 0
            && limits.window_ms > 0
            && limits.max_concurrent_fetches > 0;
        prop_assert_eq!(limits.validate().is_ok(), expected_ok);
    }

    #[test]
    fn plan_fetch_partitions_every_object_exactly_once_and_round_trips_json(
        object_sizes in prop::collection::vec(0_u64..=4096_u64, 0..48),
        limits in arb_positive_share_limits(),
    ) {
        let total_objects = u64::try_from(object_sizes.len()).unwrap_or(u64::MAX);
        let expected_total_bytes: u64 = object_sizes
            .iter()
            .copied()
            .fold(0_u64, u64::saturating_add);

        let mut cursor = 0_u64;
        let mut seen_objects = 0_u64;
        let mut seen_bytes = 0_u64;
        let mut steps = 0_usize;

        loop {
            steps += 1;
            prop_assert!(steps <= object_sizes.len() + 2, "resume loop did not converge");

            let page = plan_fetch(&object_sizes, cursor, &limits);
            prop_assert_eq!(page.start, cursor);
            prop_assert_eq!(page.is_capped(), !page.is_complete());
            prop_assert_eq!(page.end(), page.start.saturating_add(page.objects));

            // FetchPage JSON round-trip.
            let json_res = serde_json::to_vec(&page);
            prop_assert!(json_res.is_ok());
            if let Ok(bytes) = json_res {
                let decoded = serde_json::from_slice::<FetchPage>(&bytes);
                prop_assert_eq!(decoded.ok(), Some(page.clone()));
            }

            seen_objects = seen_objects.saturating_add(page.objects);
            seen_bytes = seen_bytes.saturating_add(page.bytes);

            match page.resume_from {
                Some(next) => {
                    prop_assert!(page.is_capped());
                    prop_assert!(page.objects >= 1, "capped page must make forward progress");
                    prop_assert_eq!(next, page.end());
                    cursor = next;
                }
                None => {
                    prop_assert!(page.is_complete());
                    break;
                }
            }
        }

        prop_assert_eq!(seen_objects, total_objects);
        prop_assert_eq!(seen_bytes, expected_total_bytes);
    }
}

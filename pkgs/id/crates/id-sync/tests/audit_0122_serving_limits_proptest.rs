//! Property-based tests for `id_sync::serving_limits` (Crate Audit 1A, Run 0122).
//!
//! Covers `ShareServingLimits::effective` clamping and validation,
//! `OwnerAggregateLimits::validate`, `FetchPage` / `FetchCap` JSON round-trips,
//! and `plan_fetch` pagination, cap-consistency, and resume-chain completeness.

use id_sync::serving_limits::{
    FetchCap, FetchPage, LimitsError, OwnerAggregateLimits, ShareServingLimits, plan_fetch,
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
    (1_u64..=32_u64, 1_u64..=4096_u64, 1_u32..=120_u32).prop_map(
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
    #[test]
    fn share_limits_effective_never_exceeds_platform_ceilings(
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
    }

    #[test]
    fn share_limits_validate_and_json_round_trip(limits in arb_share_limits()) {
        let expected_ok = limits.max_objects_per_fetch > 0
            && limits.max_bytes_per_fetch > 0
            && limits.max_requests_per_minute > 0;
        let validation = limits.validate();
        prop_assert_eq!(validation.is_ok(), expected_ok);
        if let Err(err) = validation {
            prop_assert!(!err.to_string().is_empty());
        }

        let encoded = serde_json::to_string(&limits)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        let decoded: ShareServingLimits = serde_json::from_str(&encoded)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        prop_assert_eq!(decoded, limits);
    }

    #[test]
    fn owner_limits_validate_and_json_round_trip(limits in arb_owner_limits()) {
        let expected_ok = limits.max_objects_per_window > 0
            && limits.max_bytes_per_window > 0
            && limits.window_ms > 0
            && limits.max_concurrent_fetches > 0;
        let validation = limits.validate();
        prop_assert_eq!(validation.is_ok(), expected_ok);
        if let Err(LimitsError::Zero(field)) = validation {
            prop_assert!(!field.is_empty());
        }

        let encoded = serde_json::to_string(&limits)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        let decoded: OwnerAggregateLimits = serde_json::from_str(&encoded)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        prop_assert_eq!(decoded, limits);
    }

    #[test]
    fn plan_fetch_resume_chain_covers_all_objects_when_each_fits_byte_cap(
        sizes in proptest::collection::vec(1_u64..=512_u64, 0..48),
        max_objects in 1_u64..=12_u64,
        max_bytes in 512_u64..=4096_u64,
    ) {
        let limits = ShareServingLimits {
            max_objects_per_fetch: max_objects,
            max_bytes_per_fetch: max_bytes,
            max_requests_per_minute: 60,
        };
        let total_objects = u64::try_from(sizes.len())
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        let total_bytes: u64 = sizes.iter().copied().sum();

        let mut cursor = 0_u64;
        let mut served_objects = 0_u64;
        let mut served_bytes = 0_u64;

        for _ in 0..=sizes.len() {
            let page = plan_fetch(&sizes, cursor, &limits);
            prop_assert_eq!(page.start, cursor);
            prop_assert_eq!(page.is_capped(), page.capped_by.is_some());
            prop_assert_eq!(page.is_complete(), !page.is_capped());
            prop_assert_eq!(page.capped_by.is_some(), page.resume_from.is_some());
            prop_assert!(page.objects <= limits.max_objects_per_fetch);
            prop_assert!(page.bytes <= limits.max_bytes_per_fetch);

            served_objects = served_objects.saturating_add(page.objects);
            served_bytes = served_bytes.saturating_add(page.bytes);

            let encoded = serde_json::to_string(&page)
                .map_err(|err| TestCaseError::fail(err.to_string()))?;
            let decoded: FetchPage = serde_json::from_str(&encoded)
                .map_err(|err| TestCaseError::fail(err.to_string()))?;
            prop_assert_eq!(decoded, page);

            if let Some(next) = page.resume_from {
                prop_assert!(next > cursor);
                prop_assert_eq!(next, page.end());
                cursor = next;
            } else {
                break;
            }
        }

        prop_assert_eq!(served_objects, total_objects);
        prop_assert_eq!(served_bytes, total_bytes);
    }

    #[test]
    fn plan_fetch_past_end_returns_complete_empty_page(
        sizes in proptest::collection::vec(0_u64..=1024_u64, 0..16),
        extra in 0_u64..=100_u64,
        limits in arb_positive_share_limits(),
    ) {
        let len_u64 = u64::try_from(sizes.len())
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        let from = len_u64.saturating_add(extra);
        let page = plan_fetch(&sizes, from, &limits);
        prop_assert!(page.is_empty());
        prop_assert!(page.is_complete());
        prop_assert_eq!(page.bytes, 0);
        prop_assert_eq!(page.resume_from, None);
    }
}

#[test]
fn fetch_cap_names_are_stable() {
    assert_eq!(FetchCap::Objects.name(), "objects");
    assert_eq!(FetchCap::Bytes.name(), "bytes");
}

//! Property-based tests for `id_sync::serving_limits` caps, validation, and fetch paging (Refs #5802, #14841).

use id_sync::serving_limits::{
    FetchCap, FetchPage, LimitsError, OwnerAggregateLimits, ShareServingLimits, plan_fetch,
};
use proptest::prelude::*;

fn arb_share_limits() -> impl Strategy<Value = ShareServingLimits> {
    (1u64..=100_000, 1u64..=500_000_000, 1u32..=1_000).prop_map(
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
    (
        1u64..=1_000_000,
        1u64..=1_000_000_000,
        1u64..=600_000,
        1u32..=512,
    )
        .prop_map(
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
    fn effective_limits_always_clamped_to_platform_ceilings(
        owner in prop::option::of(arb_share_limits()),
        ceilings in arb_share_limits(),
    ) {
        let eff = ShareServingLimits::effective(owner.as_ref(), &ceilings);

        prop_assert!(eff.max_objects_per_fetch <= ceilings.max_objects_per_fetch);
        prop_assert!(eff.max_bytes_per_fetch <= ceilings.max_bytes_per_fetch);
        prop_assert!(eff.max_requests_per_minute <= ceilings.max_requests_per_minute);

        let base = owner.unwrap_or_else(ShareServingLimits::v1_defaults);
        prop_assert_eq!(eff.max_objects_per_fetch, base.max_objects_per_fetch.min(ceilings.max_objects_per_fetch));
        prop_assert_eq!(eff.max_bytes_per_fetch, base.max_bytes_per_fetch.min(ceilings.max_bytes_per_fetch));
        prop_assert_eq!(eff.max_requests_per_minute, base.max_requests_per_minute.min(ceilings.max_requests_per_minute));

        // Clamping is idempotent.
        prop_assert_eq!(ShareServingLimits::effective(Some(&eff), &ceilings), eff);
    }

    #[test]
    fn validation_accepts_all_nonzero_and_refuses_first_zero_field(
        share in arb_share_limits(),
        owner in arb_owner_limits(),
    ) {
        prop_assert_eq!(share.validate(), Ok(()));
        prop_assert_eq!(owner.validate(), Ok(()));

        let mut s = share;
        s.max_objects_per_fetch = 0;
        prop_assert_eq!(s.validate(), Err(LimitsError::Zero("max_objects_per_fetch")));

        let mut s = share;
        s.max_bytes_per_fetch = 0;
        prop_assert_eq!(s.validate(), Err(LimitsError::Zero("max_bytes_per_fetch")));

        let mut s = share;
        s.max_requests_per_minute = 0;
        prop_assert_eq!(s.validate(), Err(LimitsError::Zero("max_requests_per_minute")));

        let mut o = owner;
        o.max_objects_per_window = 0;
        prop_assert_eq!(o.validate(), Err(LimitsError::Zero("max_objects_per_window")));

        let mut o = owner;
        o.max_bytes_per_window = 0;
        prop_assert_eq!(o.validate(), Err(LimitsError::Zero("max_bytes_per_window")));

        let mut o = owner;
        o.window_ms = 0;
        prop_assert_eq!(o.validate(), Err(LimitsError::Zero("window_ms")));

        let mut o = owner;
        o.max_concurrent_fetches = 0;
        prop_assert_eq!(o.validate(), Err(LimitsError::Zero("max_concurrent_fetches")));
    }

    #[test]
    fn plan_fetch_partitions_snapshot_exactly_without_dropping_or_duplicating(
        sizes in prop::collection::vec(0u64..=5_000, 0..48),
        max_objects in 1u64..=12,
        max_bytes in 1u64..=4_000,
    ) {
        let limits = ShareServingLimits {
            max_objects_per_fetch: max_objects,
            max_bytes_per_fetch: max_bytes,
            max_requests_per_minute: 60,
        };

        let mut cursor = 0u64;
        let mut total_objects = 0u64;
        let mut total_bytes = 0u64;
        let expected_bytes: u64 = sizes.iter().copied().fold(0u64, u64::saturating_add);
        let total_len = u64::try_from(sizes.len())
            .map_err(|err| TestCaseError::fail(format!("len conversion: {err}")))?;

        for _ in 0..=(sizes.len() + 1) {
            let page = plan_fetch(&sizes, cursor, &limits);
            prop_assert_eq!(page.start, cursor);
            prop_assert_eq!(page.is_capped(), page.capped_by.is_some());
            prop_assert_eq!(page.is_complete(), page.capped_by.is_none());
            prop_assert_eq!(page.is_empty(), page.objects == 0);
            prop_assert_eq!(page.capped_by.is_some(), page.resume_from.is_some());
            prop_assert_eq!(page.end(), cursor.saturating_add(page.objects));

            if cursor < total_len {
                // Every non-empty remaining cut serves at least one object (atomic object rule).
                prop_assert!(page.objects >= 1);
                prop_assert!(page.objects <= max_objects);
                if page.objects > 1 {
                    prop_assert!(page.bytes <= max_bytes);
                }
            } else {
                prop_assert!(page.is_empty());
                prop_assert!(page.is_complete());
            }

            total_objects = total_objects.saturating_add(page.objects);
            total_bytes = total_bytes.saturating_add(page.bytes);

            match (page.capped_by, page.resume_from) {
                (Some(cap), Some(next)) => {
                    prop_assert_eq!(next, page.end());
                    prop_assert!(next > cursor);
                    prop_assert!(!cap.name().is_empty());
                    cursor = next;
                }
                (None, None) => {
                    prop_assert_eq!(page.end(), total_len);
                    break;
                }
                _ => return Err(TestCaseError::fail("capped_by and resume_from must be set together")),
            }
        }

        prop_assert_eq!(total_objects, total_len);
        prop_assert_eq!(total_bytes, expected_bytes);

        // Starting at or past end always yields an empty, complete page.
        let past_end = plan_fetch(&sizes, total_len.saturating_add(5), &limits);
        prop_assert!(past_end.is_empty());
        prop_assert!(past_end.is_complete());
    }

    #[test]
    fn limits_and_fetch_page_json_round_trip(
        share in arb_share_limits(),
        owner in arb_owner_limits(),
        start in 0u64..1_000,
        objects in 0u64..1_000,
        bytes in 0u64..10_000_000,
        capped in any::<bool>(),
        cap_objects in any::<bool>(),
    ) {
        let share_json = serde_json::to_string(&share)
            .map_err(|err| TestCaseError::fail(format!("share to_string: {err}")))?;
        let share_back: ShareServingLimits = serde_json::from_str(&share_json)
            .map_err(|err| TestCaseError::fail(format!("share from_str: {err}")))?;
        prop_assert_eq!(share_back, share);

        let owner_json = serde_json::to_string(&owner)
            .map_err(|err| TestCaseError::fail(format!("owner to_string: {err}")))?;
        let owner_back: OwnerAggregateLimits = serde_json::from_str(&owner_json)
            .map_err(|err| TestCaseError::fail(format!("owner from_str: {err}")))?;
        prop_assert_eq!(owner_back, owner);

        let page = FetchPage {
            start,
            objects,
            bytes,
            capped_by: capped.then_some(if cap_objects {
                FetchCap::Objects
            } else {
                FetchCap::Bytes
            }),
            resume_from: capped.then_some(start.saturating_add(objects)),
        };
        let page_json = serde_json::to_string(&page)
            .map_err(|err| TestCaseError::fail(format!("page to_string: {err}")))?;
        let page_back: FetchPage = serde_json::from_str(&page_json)
            .map_err(|err| TestCaseError::fail(format!("page from_str: {err}")))?;
        prop_assert_eq!(page_back, page);
    }
}

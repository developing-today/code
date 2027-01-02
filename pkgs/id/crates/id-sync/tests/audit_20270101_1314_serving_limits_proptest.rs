//! Property-based tests for `id_sync::serving_limits` (`ShareServingLimits`,
//! `OwnerAggregateLimits`, `FetchCap`, `FetchPage`, and `plan_fetch`).

use id_sync::serving_limits::{
    FetchCap, FetchPage, LimitsError, OwnerAggregateLimits, ShareServingLimits, plan_fetch,
};
use proptest::prelude::*;

fn arb_limits() -> impl Strategy<Value = ShareServingLimits> {
    (1u64..=12u64, 1u64..=512u64, 1u32..=120u32).prop_map(
        |(max_objects_per_fetch, max_bytes_per_fetch, max_requests_per_minute)| {
            ShareServingLimits {
                max_objects_per_fetch,
                max_bytes_per_fetch,
                max_requests_per_minute,
            }
        },
    )
}

#[test]
fn validate_refuses_zero_limits_and_fetch_cap_names() {
    let defaults = ShareServingLimits::v1_defaults();
    assert!(defaults.validate().is_ok());

    assert_eq!(
        ShareServingLimits {
            max_objects_per_fetch: 0,
            ..defaults
        }
        .validate(),
        Err(LimitsError::Zero("max_objects_per_fetch"))
    );
    assert_eq!(
        ShareServingLimits {
            max_bytes_per_fetch: 0,
            ..defaults
        }
        .validate(),
        Err(LimitsError::Zero("max_bytes_per_fetch"))
    );
    assert_eq!(
        ShareServingLimits {
            max_requests_per_minute: 0,
            ..defaults
        }
        .validate(),
        Err(LimitsError::Zero("max_requests_per_minute"))
    );

    let agg = OwnerAggregateLimits {
        max_objects_per_window: 10,
        max_bytes_per_window: 100,
        window_ms: 1_000,
        max_concurrent_fetches: 2,
    };
    assert!(agg.validate().is_ok());
    assert_eq!(
        OwnerAggregateLimits {
            max_objects_per_window: 0,
            ..agg
        }
        .validate(),
        Err(LimitsError::Zero("max_objects_per_window"))
    );
    assert_eq!(
        OwnerAggregateLimits {
            max_concurrent_fetches: 0,
            ..agg
        }
        .validate(),
        Err(LimitsError::Zero("max_concurrent_fetches"))
    );

    assert_eq!(FetchCap::Objects.name(), "objects");
    assert_eq!(FetchCap::Bytes.name(), "bytes");
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn effective_limits_always_clamp_to_platform_ceilings(
        owner in arb_limits(),
        ceiling in arb_limits(),
    ) {
        let eff_tuned = ShareServingLimits::effective(Some(&owner), &ceiling);
        prop_assert!(eff_tuned.max_objects_per_fetch <= ceiling.max_objects_per_fetch);
        prop_assert!(eff_tuned.max_bytes_per_fetch <= ceiling.max_bytes_per_fetch);
        prop_assert!(eff_tuned.max_requests_per_minute <= ceiling.max_requests_per_minute);
        prop_assert!(eff_tuned.max_objects_per_fetch <= owner.max_objects_per_fetch);
        prop_assert!(eff_tuned.max_bytes_per_fetch <= owner.max_bytes_per_fetch);
        prop_assert!(eff_tuned.max_requests_per_minute <= owner.max_requests_per_minute);

        let eff_default = ShareServingLimits::effective(None, &ceiling);
        let v1 = ShareServingLimits::v1_defaults();
        prop_assert_eq!(
            eff_default.max_objects_per_fetch,
            v1.max_objects_per_fetch.min(ceiling.max_objects_per_fetch)
        );
        prop_assert_eq!(
            eff_default.max_bytes_per_fetch,
            v1.max_bytes_per_fetch.min(ceiling.max_bytes_per_fetch)
        );
        prop_assert_eq!(
            eff_default.max_requests_per_minute,
            v1.max_requests_per_minute.min(ceiling.max_requests_per_minute)
        );
    }

    #[test]
    fn plan_fetch_partitions_snapshot_exactly_and_never_drops_objects(
        sizes in prop::collection::vec(0u64..=300u64, 0..=40),
        limits in arb_limits(),
    ) {
        let total_objs = u64::try_from(sizes.len()).unwrap_or(u64::MAX);
        let total_bytes: u64 = sizes.iter().copied().fold(0u64, u64::saturating_add);

        let mut cursor = 0u64;
        let mut served_objs = 0u64;
        let mut served_bytes = 0u64;
        let mut steps = 0usize;

        loop {
            let page = plan_fetch(&sizes, cursor, &limits);
            prop_assert_eq!(page.start, cursor);
            prop_assert_eq!(page.is_capped(), page.resume_from.is_some());
            prop_assert_eq!(page.is_complete(), page.resume_from.is_none());

            // Atomic single-object rule: only a 1-object page may exceed the byte cap.
            if page.objects > 1 {
                prop_assert!(page.objects <= limits.max_objects_per_fetch);
                prop_assert!(page.bytes <= limits.max_bytes_per_fetch);
            }

            served_objs = served_objs.saturating_add(page.objects);
            served_bytes = served_bytes.saturating_add(page.bytes);
            steps += 1;
            prop_assert!(steps <= sizes.len().saturating_add(1));

            match page.resume_from {
                Some(next) => {
                    prop_assert!(next > cursor);
                    prop_assert_eq!(next, cursor.saturating_add(page.objects));
                    cursor = next;
                }
                None => break,
            }
        }

        prop_assert_eq!(served_objs, total_objs);
        prop_assert_eq!(served_bytes, total_bytes);
    }

    #[test]
    fn fetch_page_serde_roundtrip(
        start in any::<u64>(),
        objects in any::<u64>(),
        bytes in any::<u64>(),
        capped in prop::option::of(prop_oneof![Just(FetchCap::Objects), Just(FetchCap::Bytes)]),
    ) {
        let resume_from = capped.map(|_| start.saturating_add(objects));
        let page = FetchPage {
            start,
            objects,
            bytes,
            capped_by: capped,
            resume_from,
        };
        let json = serde_json::to_string(&page)
            .map_err(|err| TestCaseError::fail(format!("serialize failed: {err}")))?;
        let decoded: FetchPage = serde_json::from_str(&json)
            .map_err(|err| TestCaseError::fail(format!("deserialize failed: {err}")))?;
        prop_assert_eq!(decoded, page);
    }
}

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::serving_limits::{
    DEFAULT_MAX_BYTES_PER_FETCH, DEFAULT_MAX_OBJECTS_PER_FETCH, DEFAULT_MAX_REQUESTS_PER_MINUTE,
    FetchCap, LimitsError, OwnerAggregateLimits, RATE_WINDOW_MS, ShareServingLimits, plan_fetch,
};

#[test]
fn serving_limits_defaults_effective_and_validation() {
    assert_eq!(RATE_WINDOW_MS, 60_000);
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
    assert!(defaults.validate().is_ok());

    let ceiling = ShareServingLimits {
        max_objects_per_fetch: 100,
        max_bytes_per_fetch: 1_000,
        max_requests_per_minute: 10,
    };
    let owner = ShareServingLimits {
        max_objects_per_fetch: 50,
        max_bytes_per_fetch: 2_000,
        max_requests_per_minute: 5,
    };
    let eff = ShareServingLimits::effective(Some(&owner), &ceiling);
    assert_eq!(eff.max_objects_per_fetch, 50);
    assert_eq!(eff.max_bytes_per_fetch, 1_000);
    assert_eq!(eff.max_requests_per_minute, 5);

    let zero_obj = ShareServingLimits {
        max_objects_per_fetch: 0,
        ..ceiling
    };
    assert_eq!(
        zero_obj.validate(),
        Err(LimitsError::Zero("max_objects_per_fetch"))
    );

    let zero_agg = OwnerAggregateLimits {
        max_objects_per_window: 0,
        max_bytes_per_window: 100,
        window_ms: 1_000,
        max_concurrent_fetches: 1,
    };
    assert_eq!(
        zero_agg.validate(),
        Err(LimitsError::Zero("max_objects_per_window"))
    );
}

#[test]
fn plan_fetch_enforces_object_and_byte_caps() {
    assert_eq!(FetchCap::Objects.name(), "objects");
    assert_eq!(FetchCap::Bytes.name(), "bytes");

    let limits = ShareServingLimits {
        max_objects_per_fetch: 2,
        max_bytes_per_fetch: 100,
        max_requests_per_minute: 10,
    };
    let sizes = [10, 10, 10];
    let p1 = plan_fetch(&sizes, 0, &limits);
    assert_eq!(p1.objects, 2);
    assert_eq!(p1.capped_by, Some(FetchCap::Objects));
    assert_eq!(p1.resume_from, Some(2));

    let p2 = plan_fetch(&sizes, 2, &limits);
    assert_eq!(p2.objects, 1);
    assert_eq!(p2.capped_by, None);
    assert_eq!(p2.resume_from, None);
}

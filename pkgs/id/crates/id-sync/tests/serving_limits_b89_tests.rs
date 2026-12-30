#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::serving_limits::{
    FetchCap, LimitsError, OwnerAggregateLimits, OwnerAggregateTracker, RATE_WINDOW_MS,
    RateLimiter, ServingGate, ServingRefusal, ShareServingLimits, plan_fetch,
};

#[test]
fn effective_clamps_owner_limits_to_platform_ceilings_and_validates() {
    let ceiling = ShareServingLimits::v1_defaults();
    ceiling.validate().unwrap();

    let owner = ShareServingLimits {
        max_objects_per_fetch: ceiling.max_objects_per_fetch + 50,
        max_bytes_per_fetch: 512,
        max_requests_per_minute: ceiling.max_requests_per_minute + 10,
    };
    let eff = ShareServingLimits::effective(Some(&owner), &ceiling);
    assert_eq!(eff.max_objects_per_fetch, ceiling.max_objects_per_fetch);
    assert_eq!(eff.max_bytes_per_fetch, 512);
    assert_eq!(eff.max_requests_per_minute, ceiling.max_requests_per_minute);

    let zero = ShareServingLimits {
        max_objects_per_fetch: 0,
        max_bytes_per_fetch: 100,
        max_requests_per_minute: 10,
    };
    assert!(matches!(zero.validate(), Err(LimitsError::Zero(_))));
}

#[test]
fn plan_fetch_caps_by_objects_and_bytes_with_resume_cursor() {
    let limits = ShareServingLimits {
        max_objects_per_fetch: 2,
        max_bytes_per_fetch: 100,
        max_requests_per_minute: 60,
    };
    let page = plan_fetch(&[10, 20, 30], 0, &limits);
    assert_eq!(page.objects, 2);
    assert_eq!(page.bytes, 30);
    assert_eq!(page.capped_by, Some(FetchCap::Objects));
    assert_eq!(page.resume_from, Some(2));
    assert_eq!(FetchCap::Objects.name(), "objects");

    let byte_limits = ShareServingLimits {
        max_objects_per_fetch: 10,
        max_bytes_per_fetch: 25,
        max_requests_per_minute: 60,
    };
    let byte_page = plan_fetch(&[10, 10, 10], 0, &byte_limits);
    assert_eq!(byte_page.objects, 2);
    assert_eq!(byte_page.capped_by, Some(FetchCap::Bytes));
    assert_eq!(byte_page.resume_from, Some(2));
}

#[test]
fn rate_limiter_and_owner_tracker_enforce_windows_and_concurrency() {
    let limits = ShareServingLimits {
        max_objects_per_fetch: 10,
        max_bytes_per_fetch: 1_000,
        max_requests_per_minute: 2,
    };
    let mut rl = RateLimiter::new();
    rl.check("s1", "r1", &limits, 1_000).unwrap();
    rl.check("s1", "r1", &limits, 2_000).unwrap();
    assert!(matches!(
        rl.check("s1", "r1", &limits, 3_000),
        Err(ServingRefusal::RateLimited { .. })
    ));
    rl.prune(1_000 + RATE_WINDOW_MS + 1);
    rl.check("s1", "r1", &limits, 1_000 + RATE_WINDOW_MS + 1)
        .unwrap();

    let agg_limits = OwnerAggregateLimits {
        max_objects_per_window: 5,
        max_bytes_per_window: 100,
        window_ms: 10_000,
        max_concurrent_fetches: 1,
    };
    agg_limits.validate().unwrap();
    let mut tracker = OwnerAggregateTracker::new(agg_limits);
    tracker.begin_fetch("owner-a").unwrap();
    assert_eq!(
        tracker.begin_fetch("owner-a"),
        Err(ServingRefusal::OwnerConcurrencyExceeded)
    );
    tracker.end_fetch("owner-a");
    tracker.begin_fetch("owner-a").unwrap();

    let mut gate = ServingGate::new(agg_limits);
    let served = gate
        .serve_fetch(
            "owner-b",
            "share-1",
            "reader-1",
            &[40, 40],
            0,
            &limits,
            1_000,
        )
        .unwrap();
    assert_eq!(served.objects, 2);
    assert_eq!(
        gate.serve_fetch("owner-b", "share-1", "reader-1", &[40], 0, &limits, 1_001),
        Err(ServingRefusal::OwnerAggregateExceeded)
    );
}

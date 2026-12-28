//! Integration tests for `id_sync::serving_limits` (`#5802`, `#14841`).
//!
//! Verifies `ShareServingLimits` defaults and ceiling clamping, `plan_fetch`
//! object/byte cap pagination, atomic single-object progress, and wire names.

use id_sync::serving_limits::{
    DEFAULT_MAX_BYTES_PER_FETCH, DEFAULT_MAX_OBJECTS_PER_FETCH, DEFAULT_MAX_REQUESTS_PER_MINUTE,
    FetchCap, RATE_WINDOW_MS, ShareServingLimits, plan_fetch,
};

#[test]
fn share_serving_limits_defaults_and_effective_clamping() {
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
    assert_eq!(RATE_WINDOW_MS, 60_000);
    assert_eq!(FetchCap::Objects.name(), "objects");
    assert_eq!(FetchCap::Bytes.name(), "bytes");

    let ceilings = ShareServingLimits {
        max_objects_per_fetch: 500,
        max_bytes_per_fetch: 5_000_000,
        max_requests_per_minute: 30,
    };

    // Unconfigured owner uses v1 defaults clamped to platform ceilings.
    assert_eq!(ShareServingLimits::effective(None, &ceilings), ceilings);

    // Owner tuning below ceiling is kept; above ceiling is clamped.
    let owner = ShareServingLimits {
        max_objects_per_fetch: 250,
        max_bytes_per_fetch: 10_000_000,
        max_requests_per_minute: 15,
    };
    assert_eq!(
        ShareServingLimits::effective(Some(&owner), &ceilings),
        ShareServingLimits {
            max_objects_per_fetch: 250,
            max_bytes_per_fetch: 5_000_000,
            max_requests_per_minute: 15,
        }
    );
}

#[test]
fn plan_fetch_partitions_snapshot_under_object_and_byte_caps() {
    let limits = ShareServingLimits {
        max_objects_per_fetch: 2,
        max_bytes_per_fetch: 100,
        max_requests_per_minute: 60,
    };
    let sizes = [40u64, 40, 60, 70, 20];

    let p1 = plan_fetch(&sizes, 0, &limits);
    assert_eq!(p1.start, 0);
    assert_eq!(p1.objects, 2);
    assert_eq!(p1.bytes, 80);
    assert_eq!(p1.end(), 2);
    assert!(p1.is_capped());
    assert!(!p1.is_complete());
    assert_eq!(p1.capped_by, Some(FetchCap::Objects));
    assert_eq!(p1.resume_from, Some(2));

    let p2 = plan_fetch(&sizes, 2, &limits);
    assert_eq!(p2.start, 2);
    assert_eq!(p2.objects, 1);
    assert_eq!(p2.bytes, 60);
    assert_eq!(p2.end(), 3);
    assert_eq!(p2.capped_by, Some(FetchCap::Bytes));
    assert_eq!(p2.resume_from, Some(3));

    let p3 = plan_fetch(&sizes, 3, &limits);
    assert_eq!(p3.start, 3);
    assert_eq!(p3.objects, 2);
    assert_eq!(p3.bytes, 90);
    assert_eq!(p3.end(), 5);
    assert!(p3.is_complete());
    assert!(!p3.is_capped());
    assert_eq!(p3.capped_by, None);
    assert_eq!(p3.resume_from, None);

    // Past-end cursor returns an empty completed page.
    let tail = plan_fetch(&sizes, 5, &limits);
    assert!(tail.is_empty());
    assert!(tail.is_complete());
}

#[test]
fn plan_fetch_serves_oversized_single_object_atomically() {
    let limits = ShareServingLimits {
        max_objects_per_fetch: 10,
        max_bytes_per_fetch: 50,
        max_requests_per_minute: 60,
    };
    let sizes = [200u64, 10];

    let p1 = plan_fetch(&sizes, 0, &limits);
    assert_eq!(p1.objects, 1);
    assert_eq!(p1.bytes, 200);
    assert_eq!(p1.capped_by, Some(FetchCap::Bytes));
    assert_eq!(p1.resume_from, Some(1));

    let p2 = plan_fetch(&sizes, 1, &limits);
    assert_eq!(p2.objects, 1);
    assert_eq!(p2.bytes, 10);
    assert!(p2.is_complete());
}

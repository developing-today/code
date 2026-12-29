//! Serving-limits pagination and rate-window regression tests for `id-sync`.

use id_sync::serving_limits::{
    DEFAULT_MAX_BYTES_PER_FETCH, DEFAULT_MAX_OBJECTS_PER_FETCH, DEFAULT_MAX_REQUESTS_PER_MINUTE,
    FetchCap, RATE_WINDOW_MS, RateLimiter, ShareServingLimits, plan_fetch,
};

#[test]
fn plan_fetch_partitions_snapshot_exactly_under_object_and_byte_caps() {
    let limits = ShareServingLimits {
        max_objects_per_fetch: 3,
        max_bytes_per_fetch: 100,
        max_requests_per_minute: 10,
    };
    // Include one atomic object (150 bytes) larger than max_bytes_per_fetch.
    let sizes = [40u64, 40, 40, 150, 20, 20, 20, 20];

    let mut cursor = 0u64;
    let mut visited_objects = 0u64;
    let mut visited_bytes = 0u64;
    let mut pages = 0usize;

    loop {
        let page = plan_fetch(&sizes, cursor, &limits);
        assert_eq!(page.start, cursor);
        assert!(page.objects >= 1);
        visited_objects += page.objects;
        visited_bytes += page.bytes;
        pages += 1;

        if page.is_complete() {
            assert!(!page.is_capped());
            assert_eq!(page.resume_from, None);
            break;
        }
        assert!(page.is_capped());
        match page.resume_from {
            Some(next) => {
                assert_eq!(next, cursor + page.objects);
                cursor = next;
            }
            None => {
                assert!(
                    page.resume_from.is_some(),
                    "capped page must carry resume_from"
                );
                break;
            }
        }
    }

    assert_eq!(visited_objects, sizes.len() as u64);
    assert_eq!(visited_bytes, sizes.iter().sum::<u64>());
    assert!(pages >= 4);
    assert_eq!(FetchCap::Objects.name(), "objects");
    assert_eq!(FetchCap::Bytes.name(), "bytes");
}

#[test]
fn effective_limits_clamp_to_platform_ceilings_and_rate_limiter_resets_after_window() {
    let ceilings = ShareServingLimits::v1_defaults();
    assert_eq!(
        ceilings.max_objects_per_fetch,
        DEFAULT_MAX_OBJECTS_PER_FETCH
    );
    assert_eq!(ceilings.max_bytes_per_fetch, DEFAULT_MAX_BYTES_PER_FETCH);
    assert_eq!(
        ceilings.max_requests_per_minute,
        DEFAULT_MAX_REQUESTS_PER_MINUTE
    );

    let owner_attempt = ShareServingLimits {
        max_objects_per_fetch: DEFAULT_MAX_OBJECTS_PER_FETCH * 2,
        max_bytes_per_fetch: 500,
        max_requests_per_minute: 2,
    };
    let eff = ShareServingLimits::effective(Some(&owner_attempt), &ceilings);
    assert_eq!(eff.max_objects_per_fetch, DEFAULT_MAX_OBJECTS_PER_FETCH);
    assert_eq!(eff.max_bytes_per_fetch, 500);
    assert_eq!(eff.max_requests_per_minute, 2);

    let mut limiter = RateLimiter::new();
    assert!(limiter.check("share-a", "reader-1", &eff, 1_000).is_ok());
    assert!(limiter.check("share-a", "reader-1", &eff, 2_000).is_ok());
    assert!(limiter.check("share-a", "reader-1", &eff, 3_000).is_err());
    assert_eq!(limiter.tracked_windows(), 1);

    // After RATE_WINDOW_MS elapses, the same reader is admitted again.
    let next_window = 1_000 + RATE_WINDOW_MS;
    assert!(
        limiter
            .check("share-a", "reader-1", &eff, next_window)
            .is_ok()
    );

    // Pruning after window expiry clears idle state.
    limiter.prune(next_window + RATE_WINDOW_MS);
    assert_eq!(limiter.tracked_windows(), 0);
}

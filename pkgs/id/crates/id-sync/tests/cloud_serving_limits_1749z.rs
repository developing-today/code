//! Integration tests for `id-sync` public-share serving limits and platform ceiling clamping.

use id_sync::serving_limits::{
    DEFAULT_MAX_BYTES_PER_FETCH, DEFAULT_MAX_OBJECTS_PER_FETCH, DEFAULT_MAX_REQUESTS_PER_MINUTE,
    OwnerAggregateLimits, RATE_WINDOW_MS, ShareServingLimits,
};

#[test]
fn share_serving_limits_v1_defaults_match_constants() {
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
}

#[test]
fn share_serving_limits_effective_clamps_owner_tuning_to_platform_ceilings() {
    let ceilings = ShareServingLimits {
        max_objects_per_fetch: 5_000,
        max_bytes_per_fetch: 50_000_000,
        max_requests_per_minute: 30,
    };

    // Untuned owner falls back to v1 defaults, clamped to platform ceilings.
    assert_eq!(ShareServingLimits::effective(None, &ceilings), ceilings);

    // Owner can tune strictly downward, but any field above ceiling is clamped.
    let owner_tuned = ShareServingLimits {
        max_objects_per_fetch: 1_000,
        max_bytes_per_fetch: 99_000_000,
        max_requests_per_minute: 15,
    };
    let effective = ShareServingLimits::effective(Some(&owner_tuned), &ceilings);
    assert_eq!(effective.max_objects_per_fetch, 1_000);
    assert_eq!(effective.max_bytes_per_fetch, 50_000_000);
    assert_eq!(effective.max_requests_per_minute, 15);
}

#[test]
fn owner_aggregate_limits_preserves_explicit_deployment_configuration() {
    let agg = OwnerAggregateLimits {
        max_objects_per_window: 250_000,
        max_bytes_per_window: 2_000_000_000,
        window_ms: RATE_WINDOW_MS,
        max_concurrent_fetches: 16,
    };
    assert_eq!(agg.max_objects_per_window, 250_000);
    assert_eq!(agg.max_bytes_per_window, 2_000_000_000);
    assert_eq!(agg.window_ms, 60_000);
    assert_eq!(agg.max_concurrent_fetches, 16);
}

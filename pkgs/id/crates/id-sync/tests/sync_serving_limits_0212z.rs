//! Cloud-scale public-share serving limit ceiling clamping, zero-floor owner tuning,
//! and aggregate deployment window tests for `id-sync` (Refs #5855, #5781).

use id_sync::serving_limits::{
    DEFAULT_MAX_BYTES_PER_FETCH, DEFAULT_MAX_OBJECTS_PER_FETCH, DEFAULT_MAX_REQUESTS_PER_MINUTE,
    OwnerAggregateLimits, RATE_WINDOW_MS, ShareServingLimits,
};

#[test]
fn effective_limits_clamp_all_fields_independently_and_honor_strict_downward_tuning() {
    let ceilings = ShareServingLimits {
        max_objects_per_fetch: 2_000,
        max_bytes_per_fetch: 20_000_000,
        max_requests_per_minute: 20,
    };

    // Owner requesting above every ceiling is clamped to platform ceilings on all 3 axes.
    let excessive = ShareServingLimits {
        max_objects_per_fetch: u64::MAX,
        max_bytes_per_fetch: u64::MAX,
        max_requests_per_minute: u32::MAX,
    };
    assert_eq!(
        ShareServingLimits::effective(Some(&excessive), &ceilings),
        ceilings
    );

    // Owner tuning strictly below ceilings on all axes is preserved verbatim (including 0 floor).
    let paused = ShareServingLimits {
        max_objects_per_fetch: 0,
        max_bytes_per_fetch: 0,
        max_requests_per_minute: 0,
    };
    assert_eq!(
        ShareServingLimits::effective(Some(&paused), &ceilings),
        paused
    );

    // Generous ceilings above v1 defaults leave untuned owners at v1 defaults.
    let high_ceilings = ShareServingLimits {
        max_objects_per_fetch: DEFAULT_MAX_OBJECTS_PER_FETCH.saturating_mul(10),
        max_bytes_per_fetch: DEFAULT_MAX_BYTES_PER_FETCH.saturating_mul(10),
        max_requests_per_minute: DEFAULT_MAX_REQUESTS_PER_MINUTE.saturating_mul(10),
    };
    assert_eq!(
        ShareServingLimits::effective(None, &high_ceilings),
        ShareServingLimits::v1_defaults()
    );
}

#[test]
fn owner_aggregate_limits_supports_custom_multi_minute_windows_and_concurrency_caps() {
    assert_eq!(RATE_WINDOW_MS, 60_000);
    let five_min_window = RATE_WINDOW_MS.saturating_mul(5);
    let agg = OwnerAggregateLimits {
        max_objects_per_window: 1_000_000,
        max_bytes_per_window: 10_000_000_000,
        window_ms: five_min_window,
        max_concurrent_fetches: 64,
    };
    assert_eq!(agg.max_objects_per_window, 1_000_000);
    assert_eq!(agg.max_bytes_per_window, 10_000_000_000);
    assert_eq!(agg.window_ms, 300_000);
    assert_eq!(agg.max_concurrent_fetches, 64);
}

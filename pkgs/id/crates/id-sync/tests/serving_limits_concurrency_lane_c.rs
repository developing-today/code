//! Public-API concurrency, paging, and aggregate-cap tests for
//! `id_sync::serving_limits` (#5802, #14841).

use std::fmt::Debug;

use id_sync::serving_limits::{
    FetchCap, LimitsError, OwnerAggregateLimits, OwnerAggregateTracker, RATE_WINDOW_MS,
    RateLimiter, ServingGate, ServingRefusal, ShareServingLimits, plan_fetch,
};

fn ensure(cond: bool, msg: &str) -> Result<(), String> {
    if cond { Ok(()) } else { Err(msg.to_owned()) }
}

fn ensure_eq<T: PartialEq + Debug>(left: &T, right: &T, label: &str) -> Result<(), String> {
    if left == right {
        Ok(())
    } else {
        Err(format!("{label}: expected {right:?}, got {left:?}"))
    }
}

#[test]
fn effective_clamps_to_platform_ceilings_and_validate_rejects_zero() -> Result<(), String> {
    let ceilings = ShareServingLimits {
        max_objects_per_fetch: 500,
        max_bytes_per_fetch: 10_000,
        max_requests_per_minute: 30,
    };
    let owner_wide = ShareServingLimits {
        max_objects_per_fetch: 2_000,
        max_bytes_per_fetch: 5_000,
        max_requests_per_minute: 120,
    };
    let eff = ShareServingLimits::effective(Some(&owner_wide), &ceilings);
    ensure_eq(
        &eff.max_objects_per_fetch,
        &500,
        "objects clamped to ceiling",
    )?;
    ensure_eq(
        &eff.max_bytes_per_fetch,
        &5_000,
        "owner tighter byte limit kept",
    )?;
    ensure_eq(&eff.max_requests_per_minute, &30, "rpm clamped to ceiling")?;

    let zero_obj = ShareServingLimits {
        max_objects_per_fetch: 0,
        ..ceilings
    };
    ensure_eq(
        &zero_obj.validate(),
        &Err(LimitsError::Zero("max_objects_per_fetch")),
        "zero max_objects_per_fetch rejected",
    )?;

    let zero_conc = OwnerAggregateLimits {
        max_objects_per_window: 100,
        max_bytes_per_window: 10_000,
        window_ms: 60_000,
        max_concurrent_fetches: 0,
    };
    ensure_eq(
        &zero_conc.validate(),
        &Err(LimitsError::Zero("max_concurrent_fetches")),
        "zero max_concurrent_fetches rejected",
    )?;

    Ok(())
}

#[test]
fn plan_fetch_serves_oversized_object_atomically_and_partitions_losslessly() -> Result<(), String> {
    let limits = ShareServingLimits {
        max_objects_per_fetch: 3,
        max_bytes_per_fetch: 100,
        max_requests_per_minute: 60,
    };
    // Object 0 exceeds max_bytes_per_fetch (150 > 100), followed by small objects.
    let sizes = [150u64, 40, 40, 30, 20];

    let p0 = plan_fetch(&sizes, 0, &limits);
    ensure_eq(&p0.start, &0, "p0 start")?;
    ensure_eq(&p0.objects, &1, "oversized object served alone")?;
    ensure_eq(&p0.bytes, &150, "oversized object full bytes")?;
    ensure_eq(&p0.capped_by, &Some(FetchCap::Bytes), "p0 capped by bytes")?;
    ensure_eq(&p0.resume_from, &Some(1), "p0 resume_from")?;

    let p1 = plan_fetch(&sizes, 1, &limits);
    ensure_eq(&p1.objects, &2, "p1 fits 40 + 40 <= 100")?;
    ensure_eq(&p1.bytes, &80, "p1 bytes")?;
    ensure_eq(&p1.capped_by, &Some(FetchCap::Bytes), "p1 capped by bytes")?;
    ensure_eq(&p1.resume_from, &Some(3), "p1 resume_from")?;

    let p2 = plan_fetch(&sizes, 3, &limits);
    ensure_eq(&p2.objects, &2, "p2 finishes remaining 2 objects")?;
    ensure_eq(&p2.bytes, &50, "p2 bytes")?;
    ensure_eq(&p2.capped_by, &None, "final page is uncapped")?;
    ensure_eq(&p2.resume_from, &None, "final page has no resume_from")?;

    Ok(())
}

#[test]
fn serving_gate_aggregate_refusal_preserves_rate_slot_and_concurrency_bounds() -> Result<(), String>
{
    let owner_limits = OwnerAggregateLimits {
        max_objects_per_window: 5,
        max_bytes_per_window: 100,
        window_ms: 60_000,
        max_concurrent_fetches: 2,
    };
    let share_limits = ShareServingLimits {
        max_objects_per_fetch: 10,
        max_bytes_per_fetch: 200,
        max_requests_per_minute: 1,
    };

    let mut gate = ServingGate::new(owner_limits);

    // Concurrency ceiling: 2 allowed, 3rd refused with OwnerConcurrencyExceeded.
    gate.begin_owner_fetch("owner-a")
        .map_err(|err| format!("first begin failed: {err:?}"))?;
    gate.begin_owner_fetch("owner-a")
        .map_err(|err| format!("second begin failed: {err:?}"))?;
    ensure_eq(
        &gate.begin_owner_fetch("owner-a"),
        &Err(ServingRefusal::OwnerConcurrencyExceeded),
        "third concurrent fetch refused",
    )?;

    // Fetch of 120 bytes exceeds owner's 100-byte aggregate ceiling.
    // Crucially, this refusal must NOT consume the reader's 1 req/min rate slot.
    let refused = gate.serve_fetch(
        "owner-a",
        "share-1",
        "reader-1",
        &[120],
        0,
        &share_limits,
        1_000,
    );
    ensure_eq(
        &refused,
        &Err(ServingRefusal::OwnerAggregateExceeded),
        "over-aggregate fetch refused",
    )?;

    // Smaller fetch (80 bytes) from the same reader in the same window must succeed
    // because the previous aggregate refusal did not burn the rate limit slot.
    let served = gate
        .serve_fetch(
            "owner-a",
            "share-1",
            "reader-1",
            &[80],
            0,
            &share_limits,
            1_050,
        )
        .map_err(|err| format!("retry within aggregate budget failed: {err:?}"))?;
    ensure_eq(&served.bytes, &80, "served bytes")?;

    // Now the 1 req/min slot is used; a second fetch is rate limited.
    let rate_limited = gate.serve_fetch(
        "owner-a",
        "share-1",
        "reader-1",
        &[10],
        0,
        &share_limits,
        1_100,
    );
    ensure_eq(
        &rate_limited,
        &Err(ServingRefusal::RateLimited {
            retry_after_ms: RATE_WINDOW_MS - 50,
        }),
        "second admitted fetch triggers RateLimited with exact retry_after_ms",
    )?;

    // Verify RateLimiter and OwnerAggregateTracker prune cleanly after window expiry.
    let mut limiter = RateLimiter::new();
    limiter
        .check("s", "r", &share_limits, 0)
        .map_err(|err| format!("initial check failed: {err:?}"))?;
    limiter.prune(RATE_WINDOW_MS);
    ensure(
        limiter
            .check("s", "r", &share_limits, RATE_WINDOW_MS)
            .is_ok(),
        "rate window reopens after prune at window boundary",
    )?;

    let mut tracker = OwnerAggregateTracker::new(owner_limits);
    tracker.end_fetch("never-started");
    tracker.prune(120_000);

    Ok(())
}

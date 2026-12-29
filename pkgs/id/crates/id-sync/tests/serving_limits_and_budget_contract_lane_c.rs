//! Integration contract tests for `id_sync::serving_limits` and `id_sync::receive_budget`.

use id_sync::receive_budget::{ReceiveBudget, ReceivePause};
use id_sync::serving_limits::{
    FetchCap, LimitsError, OwnerAggregateLimits, RATE_WINDOW_MS, ServingGate, ServingRefusal,
    ShareServingLimits, plan_fetch,
};

#[test]
fn owner_aggregate_refusal_does_not_burn_reader_rate_slot() -> Result<(), String> {
    let owner_limits = OwnerAggregateLimits {
        max_objects_per_window: 3,
        max_bytes_per_window: 300,
        window_ms: 10_000,
        max_concurrent_fetches: 2,
    };
    owner_limits
        .validate()
        .map_err(|err| format!("valid owner limits rejected: {err}"))?;

    let share_limits = ShareServingLimits {
        max_objects_per_fetch: 2,
        max_bytes_per_fetch: 200,
        max_requests_per_minute: 2,
    };
    share_limits
        .validate()
        .map_err(|err| format!("valid share limits rejected: {err}"))?;

    let mut gate = ServingGate::new(owner_limits);

    // First fetch consumes 2 of 3 owner objects and 1 of 2 reader rate slots.
    let first = gate
        .serve_fetch(
            "owner-a",
            "share-1",
            "reader-1",
            &[50, 50],
            0,
            &share_limits,
            1_000,
        )
        .map_err(|err| format!("first fetch should succeed: {err:?}"))?;
    if first.objects != 2 || first.bytes != 100 || first.capped_by.is_some() {
        return Err(format!("unexpected first page: {first:?}"));
    }

    // Second fetch would need 2 more objects (total 4 > 3), so aggregate refuses.
    let refused = gate.serve_fetch(
        "owner-a",
        "share-2",
        "reader-1",
        &[40, 40],
        0,
        &share_limits,
        1_500,
    );
    if refused != Err(ServingRefusal::OwnerAggregateExceeded) {
        return Err(format!("expected OwnerAggregateExceeded, got {refused:?}"));
    }

    // Because the aggregate refusal did not burn reader-1's rate slot on share-1,
    // a 1-object fetch on share-1 still succeeds within the same window.
    let followup = gate
        .serve_fetch(
            "owner-a",
            "share-1",
            "reader-1",
            &[25],
            0,
            &share_limits,
            2_000,
        )
        .map_err(|err| format!("followup fetch should succeed: {err:?}"))?;
    if followup.objects != 1 || followup.bytes != 25 {
        return Err(format!("unexpected followup page: {followup:?}"));
    }

    // Third admitted request on (share-1, reader-1) in the same minute is rate-limited.
    let rate_limited = gate.serve_fetch(
        "owner-a",
        "share-1",
        "reader-1",
        &[10],
        0,
        &share_limits,
        2_500,
    );
    if !matches!(rate_limited, Err(ServingRefusal::RateLimited { retry_after_ms }) if retry_after_ms == RATE_WINDOW_MS - 1_500)
    {
        return Err(format!(
            "expected RateLimited with exact retry_after_ms, got {rate_limited:?}"
        ));
    }

    // Pruning past both windows clears expired state cleanly.
    gate.prune(1_000 + RATE_WINDOW_MS);
    let after_window = gate
        .serve_fetch(
            "owner-a",
            "share-1",
            "reader-1",
            &[10],
            0,
            &share_limits,
            1_000 + RATE_WINDOW_MS,
        )
        .map_err(|err| format!("post-window fetch should succeed: {err:?}"))?;
    if after_window.objects != 1 || after_window.bytes != 10 {
        return Err(format!("unexpected post-window page: {after_window:?}"));
    }
    Ok(())
}

#[test]
fn owner_concurrency_enforces_ceiling_and_handles_extra_end_safely() -> Result<(), String> {
    let owner_limits = OwnerAggregateLimits {
        max_objects_per_window: 100,
        max_bytes_per_window: 10_000,
        window_ms: 60_000,
        max_concurrent_fetches: 2,
    };
    let mut gate = ServingGate::new(owner_limits);

    gate.begin_owner_fetch("owner-b")
        .map_err(|err| format!("slot 1 should open: {err:?}"))?;
    gate.begin_owner_fetch("owner-b")
        .map_err(|err| format!("slot 2 should open: {err:?}"))?;

    if gate.begin_owner_fetch("owner-b") != Err(ServingRefusal::OwnerConcurrencyExceeded) {
        return Err(String::from("third concurrent fetch must be refused"));
    }

    gate.end_owner_fetch("owner-b");
    gate.begin_owner_fetch("owner-b")
        .map_err(|err| format!("freed slot should reopen: {err:?}"))?;

    gate.end_owner_fetch("owner-b");
    gate.end_owner_fetch("owner-b");
    // Extra end on an idle owner is a safe no-op.
    gate.end_owner_fetch("owner-b");
    Ok(())
}

#[test]
fn plan_fetch_partitions_snapshot_including_oversize_atomic_object() -> Result<(), String> {
    let limits = ShareServingLimits {
        max_objects_per_fetch: 2,
        max_bytes_per_fetch: 100,
        max_requests_per_minute: 10,
    };
    let sizes = [60, 50, 250, 30, 30, 30];

    let mut cursor = 0_u64;
    let mut total_objects = 0_u64;
    let mut total_bytes = 0_u64;
    let mut pages = 0_u32;

    loop {
        let page = plan_fetch(&sizes, cursor, &limits);
        if page.start != cursor {
            return Err(format!("page start {} != cursor {cursor}", page.start));
        }
        total_objects += page.objects;
        total_bytes += page.bytes;
        pages += 1;
        match (page.capped_by, page.resume_from) {
            (Some(FetchCap::Bytes | FetchCap::Objects), Some(next)) if next > cursor => {
                cursor = next;
            }
            (None, None) => break,
            other => return Err(format!("inconsistent page termination: {other:?}")),
        }
    }

    if total_objects != 6 || total_bytes != 450 || pages < 4 {
        return Err(format!(
            "unexpected partition totals: objects={total_objects}, bytes={total_bytes}, pages={pages}"
        ));
    }
    Ok(())
}

#[test]
fn zero_validation_and_receive_budget_prioritize_object_limit_before_bytes() -> Result<(), String> {
    let zero_rate = ShareServingLimits {
        max_requests_per_minute: 0,
        ..ShareServingLimits::v1_defaults()
    };
    if zero_rate.validate() != Err(LimitsError::Zero("max_requests_per_minute")) {
        return Err(String::from("expected Zero(max_requests_per_minute)"));
    }

    let mut budget = ReceiveBudget::new(2, 100);
    let snapshot = budget;
    // When both objects and bytes exceed remaining allowance, ObjectLimit is reported first
    // and neither dimension is mutated.
    if budget.accept(3, 500) != Err(ReceivePause::ObjectLimit) {
        return Err(String::from("expected ObjectLimit before ByteLimit"));
    }
    if budget != snapshot {
        return Err(String::from("denied unit must not mutate ReceiveBudget"));
    }
    if budget.accept(2, 101) != Err(ReceivePause::ByteLimit) {
        return Err(String::from("expected ByteLimit when objects fit"));
    }
    if budget != snapshot {
        return Err(String::from(
            "byte-denied unit must not mutate ReceiveBudget",
        ));
    }
    budget
        .accept(2, 100)
        .map_err(|err| format!("exact fit must succeed: {err:?}"))?;
    Ok(())
}

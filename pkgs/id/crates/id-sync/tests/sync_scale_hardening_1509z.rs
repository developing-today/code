//! Multi-tenant serving-limits isolation, byte-window aggregate throttling,
//! concurrency slot recovery, and receive-budget backpressure tests for
//! `id-sync` (Refs #4406, #25105).

use id_sync::receive_budget::{ReceiveBudget, ReceivePause};
use id_sync::serving_limits::{
    FetchCap, OwnerAggregateLimits, RATE_WINDOW_MS, ServingGate, ServingRefusal,
    ShareServingLimits, plan_fetch,
};

#[test]
fn multi_owner_serving_gate_isolates_aggregate_and_concurrency_budgets() -> Result<(), String> {
    let owner_limits = OwnerAggregateLimits {
        max_objects_per_window: 4,
        max_bytes_per_window: 400,
        window_ms: 10_000,
        max_concurrent_fetches: 1,
    };
    owner_limits
        .validate()
        .map_err(|err| format!("valid owner limits rejected: {err}"))?;

    let share_limits = ShareServingLimits {
        max_objects_per_fetch: 4,
        max_bytes_per_fetch: 400,
        max_requests_per_minute: 4,
    };
    share_limits
        .validate()
        .map_err(|err| format!("valid share limits rejected: {err}"))?;

    let mut gate = ServingGate::new(owner_limits);

    // Owner A exhausts its byte window (350 + 100 > 400) and its concurrency slot.
    let first_a = gate
        .serve_fetch(
            "owner-a",
            "share-a",
            "reader-1",
            &[200, 150],
            0,
            &share_limits,
            1_000,
        )
        .map_err(|err| format!("owner-a first fetch failed: {err:?}"))?;
    assert_eq!(first_a.objects, 2);
    assert_eq!(first_a.bytes, 350);

    let refused_a = gate.serve_fetch(
        "owner-a",
        "share-a",
        "reader-1",
        &[100],
        0,
        &share_limits,
        1_500,
    );
    assert_eq!(refused_a, Err(ServingRefusal::OwnerAggregateExceeded));

    gate.begin_owner_fetch("owner-a")
        .map_err(|err| format!("owner-a slot open failed: {err:?}"))?;
    assert_eq!(
        gate.begin_owner_fetch("owner-a"),
        Err(ServingRefusal::OwnerConcurrencyExceeded)
    );

    // Owner B remains completely unaffected by Owner A's saturation.
    gate.begin_owner_fetch("owner-b")
        .map_err(|err| format!("owner-b slot should be isolated: {err:?}"))?;
    let first_b = gate
        .serve_fetch(
            "owner-b",
            "share-b",
            "reader-2",
            &[120, 120],
            0,
            &share_limits,
            1_600,
        )
        .map_err(|err| format!("owner-b fetch should succeed: {err:?}"))?;
    assert_eq!(first_b.objects, 2);
    assert_eq!(first_b.bytes, 240);

    gate.end_owner_fetch("owner-a");
    gate.end_owner_fetch("owner-b");

    // Advancing past both windows and pruning restores full capacity for Owner A.
    gate.prune(1_000 + RATE_WINDOW_MS);
    let recovered_a = gate
        .serve_fetch(
            "owner-a",
            "share-a",
            "reader-1",
            &[100],
            0,
            &share_limits,
            1_000 + RATE_WINDOW_MS,
        )
        .map_err(|err| format!("owner-a recovery fetch failed: {err:?}"))?;
    assert_eq!(recovered_a.objects, 1);
    assert_eq!(recovered_a.bytes, 100);
    Ok(())
}

#[test]
fn plan_fetch_and_receive_budget_enforce_exact_byte_and_object_ceilings() -> Result<(), String> {
    let share_limits = ShareServingLimits {
        max_objects_per_fetch: 3,
        max_bytes_per_fetch: 150,
        max_requests_per_minute: 10,
    };
    let sizes = [40, 40, 40, 80, 80];

    let page_0 = plan_fetch(&sizes, 0, &share_limits);
    assert_eq!(page_0.start, 0);
    assert_eq!(page_0.objects, 3);
    assert_eq!(page_0.bytes, 120);
    assert_eq!(page_0.capped_by, Some(FetchCap::Objects));
    assert_eq!(page_0.resume_from, Some(3));

    let page_1 = plan_fetch(&sizes, 3, &share_limits);
    assert_eq!(page_1.start, 3);
    assert_eq!(page_1.objects, 1);
    assert_eq!(page_1.bytes, 80);
    assert_eq!(page_1.capped_by, Some(FetchCap::Bytes));
    assert_eq!(page_1.resume_from, Some(4));

    let page_2 = plan_fetch(&sizes, 4, &share_limits);
    assert_eq!(page_2.objects, 1);
    assert_eq!(page_2.bytes, 80);
    assert_eq!(page_2.capped_by, None);
    assert_eq!(page_2.resume_from, None);

    let mut budget = ReceiveBudget::new(3, 200);
    budget
        .accept(2, 120)
        .map_err(|err| format!("first accept failed: {err:?}"))?;
    assert_eq!(budget.accept(2, 50), Err(ReceivePause::ObjectLimit));
    assert_eq!(budget.accept(1, 81), Err(ReceivePause::ByteLimit));
    budget
        .accept(1, 80)
        .map_err(|err| format!("exact ceiling accept failed: {err:?}"))?;
    assert_eq!(budget.accept(1, 1), Err(ReceivePause::ObjectLimit));
    Ok(())
}

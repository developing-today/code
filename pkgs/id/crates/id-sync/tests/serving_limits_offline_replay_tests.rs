//! Defensive offline-replay verification tests for `id_sync::serving_limits`.
//!
//! Covers deterministic snapshot page partitioning and simultaneous-cap tie
//! breaking, backward clock-skew and exact window-boundary resistance across
//! `RateLimiter` and `OwnerAggregateTracker`, prune-vs-unpruned replay
//! equivalence, cross-layer refusal atomicity in `ServingGate`, configuration
//! zero-limit validation ordering, and strict serde wire tamper rejection.

use id_sync::serving_limits::{
    DEFAULT_MAX_BYTES_PER_FETCH, DEFAULT_MAX_OBJECTS_PER_FETCH, DEFAULT_MAX_REQUESTS_PER_MINUTE,
    FetchCap, FetchPage, LimitsError, OwnerAggregateLimits, OwnerAggregateTracker, RATE_WINDOW_MS,
    RateLimiter, ServingGate, ServingRefusal, ShareServingLimits, plan_fetch,
};

const fn share_limits(objects: u64, bytes: u64, rate: u32) -> ShareServingLimits {
    ShareServingLimits {
        max_objects_per_fetch: objects,
        max_bytes_per_fetch: bytes,
        max_requests_per_minute: rate,
    }
}

const fn owner_limits(
    objects: u64,
    bytes: u64,
    window_ms: u64,
    concurrent: u32,
) -> OwnerAggregateLimits {
    OwnerAggregateLimits {
        max_objects_per_window: objects,
        max_bytes_per_window: bytes,
        window_ms,
        max_concurrent_fetches: concurrent,
    }
}

#[test]
fn plan_fetch_replays_exact_partition_and_breaks_simultaneous_cap_ties_to_objects()
-> Result<(), String> {
    let sizes = [50u64, 50, 200, 10, 10, 500, 25];
    let lim = share_limits(2, 100, DEFAULT_MAX_REQUESTS_PER_MINUTE);

    // At index 2: next_objects=3 > 2 AND next_bytes=300 > 100; Objects wins deterministically.
    let first = plan_fetch(&sizes, 0, &lim);
    assert_eq!(first.start, 0);
    assert_eq!(first.objects, 2);
    assert_eq!(first.bytes, 100);
    assert_eq!(first.capped_by, Some(FetchCap::Objects));
    assert_eq!(first.resume_from, Some(2));
    assert_eq!(first.end(), 2);
    assert!(first.is_capped());
    assert!(!first.is_complete());

    // Replay the entire snapshot from 0 and verify exact partition without drops or duplicates.
    let mut cursor = 0u64;
    let mut total_objects = 0u64;
    let mut total_bytes = 0u64;
    let mut pages = Vec::new();
    loop {
        let page = plan_fetch(&sizes, cursor, &lim);
        assert_eq!(page.start, cursor);
        total_objects += page.objects;
        total_bytes += page.bytes;
        pages.push(page);
        match page.resume_from {
            Some(next) => {
                assert!(page.is_capped());
                assert_eq!(next, page.end());
                cursor = next;
            }
            None => {
                assert!(page.is_complete());
                break;
            }
        }
    }

    let expected_objects =
        u64::try_from(sizes.len()).map_err(|err| format!("length conversion failed: {err:?}"))?;
    let expected_bytes: u64 = sizes.iter().sum();
    assert_eq!(total_objects, expected_objects);
    assert_eq!(total_bytes, expected_bytes);

    // Second independent replay must produce bit-identical pages.
    let mut replay_cursor = 0u64;
    for expected_page in &pages {
        let replayed = plan_fetch(&sizes, replay_cursor, &lim);
        assert_eq!(&replayed, expected_page);
        if let Some(next) = replayed.resume_from {
            replay_cursor = next;
        }
    }

    Ok(())
}

#[test]
fn backward_clock_skew_cannot_reset_rate_or_aggregate_windows_early() -> Result<(), String> {
    let lim = share_limits(10, 1_000, 2);
    let mut rl = RateLimiter::new();

    rl.check("share-1", "reader-a", &lim, 100_000)
        .map_err(|err| format!("first check failed: {err:?}"))?;
    rl.check("share-1", "reader-a", &lim, 105_000)
        .map_err(|err| format!("second check failed: {err:?}"))?;

    // Backward clock jump (now_ms < start_ms) must NOT reset the window;
    // retry_after_ms reflects full remaining distance to start_ms + RATE_WINDOW_MS.
    assert_eq!(
        rl.check("share-1", "reader-a", &lim, 90_000),
        Err(ServingRefusal::RateLimited {
            retry_after_ms: RATE_WINDOW_MS + 10_000,
        })
    );
    assert_eq!(
        rl.remaining_requests("share-1", "reader-a", &lim, 90_000),
        0
    );

    // Exact last millisecond of the window stays closed; exact boundary opens cleanly.
    let window_end = 100_000 + RATE_WINDOW_MS;
    assert_eq!(
        rl.check("share-1", "reader-a", &lim, window_end - 1),
        Err(ServingRefusal::RateLimited { retry_after_ms: 1 })
    );
    rl.check("share-1", "reader-a", &lim, window_end)
        .map_err(|err| format!("boundary check failed: {err:?}"))?;
    assert_eq!(
        rl.remaining_requests("share-1", "reader-a", &lim, window_end),
        1
    );

    // Same backward-skew resistance for OwnerAggregateTracker.
    let mut agg = OwnerAggregateTracker::new(owner_limits(5, 500, 30_000, 2));
    agg.charge("owner-1", 5, 500, 100_000)
        .map_err(|err| format!("initial charge failed: {err:?}"))?;
    assert_eq!(
        agg.charge("owner-1", 1, 1, 80_000),
        Err(ServingRefusal::OwnerAggregateExceeded)
    );
    assert_eq!(agg.remaining_budget("owner-1", 80_000), (0, 0));
    assert_eq!(
        agg.charge("owner-1", 1, 1, 129_999),
        Err(ServingRefusal::OwnerAggregateExceeded)
    );
    agg.charge("owner-1", 5, 500, 130_000)
        .map_err(|err| format!("post-window charge failed: {err:?}"))?;

    Ok(())
}

#[test]
fn near_u64_max_timestamps_saturate_safely_without_panicking() -> Result<(), String> {
    let lim = share_limits(4, 1_000, 1);
    let mut rl = RateLimiter::new();
    let start = u64::MAX - 10;

    rl.check("share-max", "reader-max", &lim, start)
        .map_err(|err| format!("near-max check failed: {err:?}"))?;
    assert_eq!(
        rl.check("share-max", "reader-max", &lim, u64::MAX - 1),
        Err(ServingRefusal::RateLimited { retry_after_ms: 1 })
    );
    // At u64::MAX, start.saturating_add(RATE_WINDOW_MS) == u64::MAX <= now_ms,
    // so the window rolls over deterministically and prune reclaims it.
    rl.prune(u64::MAX);
    assert_eq!(rl.tracked_windows(), 0);
    rl.check("share-max", "reader-max", &lim, u64::MAX)
        .map_err(|err| format!("u64::MAX check failed: {err:?}"))?;

    let mut agg = OwnerAggregateTracker::new(owner_limits(10, 1_000, 60_000, 1));
    agg.charge("owner-max", 10, 1_000, start)
        .map_err(|err| format!("near-max charge failed: {err:?}"))?;
    assert_eq!(
        agg.charge("owner-max", 1, 1, u64::MAX - 1),
        Err(ServingRefusal::OwnerAggregateExceeded)
    );
    agg.prune(u64::MAX);
    assert_eq!(agg.tracked_windows(), 0);

    Ok(())
}

#[test]
fn pruning_preserves_exact_replay_decisions_and_retains_in_flight_owner_windows()
-> Result<(), String> {
    let o_lim = owner_limits(6, 600, 20_000, 2);
    let s_lim = share_limits(3, 300, 2);
    let mut pruned = ServingGate::new(o_lim);
    let mut unpruned = ServingGate::new(o_lim);

    let events: [(&str, &str, &str, [u64; 2], u64); 8] = [
        ("owner-a", "share-1", "r1", [100, 100], 1_000),
        ("owner-a", "share-2", "r1", [100, 100], 5_000),
        ("owner-a", "share-1", "r1", [100, 100], 10_000),
        ("owner-a", "share-1", "r1", [100, 100], 15_000),
        ("owner-a", "share-1", "r1", [100, 100], 21_000),
        ("owner-a", "share-2", "r2", [100, 100], 25_000),
        ("owner-a", "share-1", "r1", [100, 100], 61_000),
        ("owner-a", "share-1", "r1", [100, 100], 125_000),
    ];

    for (owner, share, reader, sizes, now_ms) in events {
        pruned.prune(now_ms);
        let res_pruned = pruned.serve_fetch(owner, share, reader, &sizes, 0, &s_lim, now_ms);
        let res_unpruned = unpruned.serve_fetch(owner, share, reader, &sizes, 0, &s_lim, now_ms);
        assert_eq!(res_pruned, res_unpruned);
        assert_eq!(
            pruned.owner_remaining_budget(owner, now_ms),
            unpruned.owner_remaining_budget(owner, now_ms)
        );
        assert_eq!(
            pruned.remaining_requests(share, reader, &s_lim, now_ms),
            unpruned.remaining_requests(share, reader, &s_lim, now_ms)
        );
    }

    // Hold an in-flight fetch past window expiration: prune must keep the owner window
    // until end_owner_fetch clears the in-flight count.
    pruned
        .begin_owner_fetch("owner-a")
        .map_err(|err| format!("begin_owner_fetch failed: {err:?}"))?;
    pruned.prune(200_000);
    assert_eq!(pruned.tracked_rate_windows(), 0);
    assert_eq!(pruned.tracked_owner_windows(), 1);
    assert_eq!(pruned.owner_in_flight_count("owner-a"), 1);

    // Extra end_owner_fetch calls are idempotent no-ops and allow reclamation.
    pruned.end_owner_fetch("owner-a");
    pruned.end_owner_fetch("owner-a");
    assert_eq!(pruned.owner_in_flight_count("owner-a"), 0);
    pruned.prune(200_000);
    assert_eq!(pruned.tracked_owner_windows(), 0);

    Ok(())
}

#[test]
fn gate_cross_layer_refusal_atomicity_and_cross_share_isolation() -> Result<(), String> {
    let mut gate = ServingGate::new(owner_limits(10, 250, 60_000, 1));
    let lim = share_limits(10, 1_000, 1);

    // Byte-ceiling aggregate refusal must consume neither aggregate budget nor rate slot
    // (and must not even allocate a rate window for a fresh (share, reader)).
    assert_eq!(
        gate.serve_fetch("owner-x", "share-a", "reader-1", &[300], 0, &lim, 1_000),
        Err(ServingRefusal::OwnerAggregateExceeded)
    );
    assert_eq!(gate.tracked_rate_windows(), 0);
    assert_eq!(gate.owner_remaining_budget("owner-x", 1_000), (10, 250));
    assert_eq!(
        gate.remaining_requests("share-a", "reader-1", &lim, 1_000),
        1
    );

    // A 150-byte fetch on share-a succeeds, consuming share-a's 1 rate slot and 150 owner bytes.
    let page_a = gate
        .serve_fetch("owner-x", "share-a", "reader-1", &[150], 0, &lim, 1_000)
        .map_err(|err| format!("share-a fetch failed: {err:?}"))?;
    assert_eq!(page_a.bytes, 150);
    assert_eq!(gate.owner_remaining_budget("owner-x", 1_000), (9, 100));

    // A rate-limited retry on share-a must NOT deduct from the remaining 100 owner bytes.
    assert_eq!(
        gate.serve_fetch("owner-x", "share-a", "reader-1", &[50], 0, &lim, 1_500),
        Err(ServingRefusal::RateLimited {
            retry_after_ms: RATE_WINDOW_MS - 500,
        })
    );
    assert_eq!(gate.owner_remaining_budget("owner-x", 1_500), (9, 100));

    // Another share owned by owner-x has its own rate window, yet shares the owner's 100-byte remainder.
    assert_eq!(
        gate.serve_fetch("owner-x", "share-b", "reader-1", &[101], 0, &lim, 1_500),
        Err(ServingRefusal::OwnerAggregateExceeded)
    );
    let page_b = gate
        .serve_fetch("owner-x", "share-b", "reader-1", &[100], 0, &lim, 1_500)
        .map_err(|err| format!("share-b fetch failed: {err:?}"))?;
    assert_eq!(page_b.bytes, 100);
    assert_eq!(gate.owner_remaining_budget("owner-x", 1_500), (8, 0));

    Ok(())
}

#[test]
fn configuration_validation_reports_first_zero_field_and_effective_clamps_strictly() {
    assert_eq!(
        ShareServingLimits::v1_defaults(),
        share_limits(
            DEFAULT_MAX_OBJECTS_PER_FETCH,
            DEFAULT_MAX_BYTES_PER_FETCH,
            DEFAULT_MAX_REQUESTS_PER_MINUTE,
        )
    );

    // Deterministic field validation order on ShareServingLimits.
    assert_eq!(
        share_limits(0, 0, 0).validate(),
        Err(LimitsError::Zero("max_objects_per_fetch"))
    );
    assert_eq!(
        share_limits(1, 0, 0).validate(),
        Err(LimitsError::Zero("max_bytes_per_fetch"))
    );
    assert_eq!(
        share_limits(1, 1, 0).validate(),
        Err(LimitsError::Zero("max_requests_per_minute"))
    );
    assert_eq!(share_limits(1, 1, 1).validate(), Ok(()));

    // Deterministic field validation order on OwnerAggregateLimits.
    assert_eq!(
        owner_limits(0, 0, 0, 0).validate(),
        Err(LimitsError::Zero("max_objects_per_window"))
    );
    assert_eq!(
        owner_limits(1, 0, 0, 0).validate(),
        Err(LimitsError::Zero("max_bytes_per_window"))
    );
    assert_eq!(
        owner_limits(1, 1, 0, 0).validate(),
        Err(LimitsError::Zero("window_ms"))
    );
    assert_eq!(
        owner_limits(1, 1, 1, 0).validate(),
        Err(LimitsError::Zero("max_concurrent_fetches"))
    );
    assert_eq!(owner_limits(1, 1, 1, 1).validate(), Ok(()));

    // Mixed field-by-field clamping: owner wins where tighter, ceiling wins where tighter.
    let owner_tuned = share_limits(50, 50_000, 120);
    let ceilings = share_limits(100, 10_000, 60);
    assert_eq!(
        ShareServingLimits::effective(Some(&owner_tuned), &ceilings),
        share_limits(50, 10_000, 60)
    );
}

#[test]
fn wire_types_roundtrip_deterministically_and_reject_tampered_payloads() -> Result<(), String> {
    let capped_page = FetchPage {
        start: 10,
        objects: 4,
        bytes: 4_096,
        capped_by: Some(FetchCap::Bytes),
        resume_from: Some(14),
    };
    let page_json = serde_json::to_string(&capped_page)
        .map_err(|err| format!("serialize FetchPage failed: {err:?}"))?;
    let decoded_page: FetchPage = serde_json::from_str(&page_json)
        .map_err(|err| format!("deserialize FetchPage failed: {err:?}"))?;
    assert_eq!(decoded_page, capped_page);

    for refusal in [
        ServingRefusal::RateLimited { retry_after_ms: 0 },
        ServingRefusal::RateLimited {
            retry_after_ms: RATE_WINDOW_MS,
        },
        ServingRefusal::OwnerAggregateExceeded,
        ServingRefusal::OwnerConcurrencyExceeded,
    ] {
        let raw = serde_json::to_string(&refusal)
            .map_err(|err| format!("serialize refusal failed: {err:?}"))?;
        let parsed: ServingRefusal = serde_json::from_str(&raw)
            .map_err(|err| format!("deserialize refusal failed: {err:?}"))?;
        assert_eq!(parsed, refusal);
    }

    // Tampered unknown variants, unknown fields, and missing fields must fail closed.
    assert!(serde_json::from_str::<FetchCap>(r#""unlimited""#).is_err());
    assert!(serde_json::from_str::<ServingRefusal>(r#""owner_bypassed""#).is_err());
    assert!(
        serde_json::from_str::<FetchPage>(
            r#"{"start":0,"objects":1,"bytes":10,"capped_by":"objects","resume_from":1,"extra":0}"#,
        )
        .is_err()
    );
    assert!(
        serde_json::from_str::<OwnerAggregateLimits>(
            r#"{"max_objects_per_window":1,"max_bytes_per_window":1,"window_ms":1}"#,
        )
        .is_err()
    );

    Ok(())
}

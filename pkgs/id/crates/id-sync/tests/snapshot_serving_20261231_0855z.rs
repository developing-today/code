#![forbid(unsafe_code)]
//! Integration tests for `id_sync::snapshot_serving` (#5800, #5802).
//!
//! Covers platform-ceiling clamping, object- and byte-capped snapshot paging
//! with deterministic `resume_from` cursors, past-end empty pages, owner
//! concurrency slot enforcement, rate limiting, and window pruning.

use id_sync::serving_limits::{FetchCap, OwnerAggregateLimits, ServingRefusal, ShareServingLimits};
use id_sync::snapshot_serving::{SnapshotReadContext, SnapshotServing};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn share_limits(objects: u64, bytes: u64, rate: u32) -> ShareServingLimits {
    ShareServingLimits {
        max_objects_per_fetch: objects,
        max_bytes_per_fetch: bytes,
        max_requests_per_minute: rate,
    }
}

fn owner_limits(objects: u64, bytes: u64, concurrent: u32) -> OwnerAggregateLimits {
    OwnerAggregateLimits {
        max_objects_per_window: objects,
        max_bytes_per_window: bytes,
        window_ms: 60_000,
        max_concurrent_fetches: concurrent,
    }
}

#[test]
fn effective_limits_clamp_owner_tuning_to_platform_ceilings() {
    let ceilings = share_limits(10, 4_096, 30);
    let serving = SnapshotServing::new(owner_limits(1_000, 1_000_000, 8), ceilings.clone());
    assert_eq!(serving.platform_ceilings(), &ceilings);

    let default_ctx = SnapshotReadContext {
        owner: "owner-a",
        share: "share-1",
        reader: "reader-1",
        owner_tuned_limits: None,
        now_ms: 0,
    };
    assert_eq!(serving.effective_limits(&default_ctx), ceilings);

    let tighter = share_limits(4, 1_024, 10);
    let tighter_ctx = SnapshotReadContext {
        owner_tuned_limits: Some(&tighter),
        ..default_ctx
    };
    assert_eq!(serving.effective_limits(&tighter_ctx), tighter);

    let looser = share_limits(50, 99_999, 500);
    let looser_ctx = SnapshotReadContext {
        owner_tuned_limits: Some(&looser),
        ..default_ctx
    };
    assert_eq!(serving.effective_limits(&looser_ctx), ceilings);
}

#[test]
fn object_capped_paging_resumes_in_order_and_handles_past_end_cursor() -> TestResult {
    let ceilings = share_limits(2, 10_000, 100);
    let mut serving = SnapshotServing::new(owner_limits(1_000, 1_000_000, 4), ceilings);
    let snapshot: Vec<Vec<u8>> = (0u8..5).map(|i| vec![i; 16]).collect();
    let ctx = SnapshotReadContext {
        owner: "owner-b",
        share: "share-2",
        reader: "reader-2",
        owner_tuned_limits: None,
        now_ms: 1_000,
    };

    let mut collected: Vec<Vec<u8>> = Vec::new();
    let mut cursor = 0u64;
    let mut pages = 0usize;

    loop {
        let page = serving
            .serve_page(&ctx, &snapshot, cursor)
            .map_err(|err| format!("{err:?}"))?;
        pages += 1;
        collected.extend(page.objects.iter().cloned());
        if page.is_complete() {
            assert!(!page.is_capped());
            assert_eq!(page.resume_from(), None);
            break;
        }
        assert!(page.is_capped());
        assert_eq!(page.fetch.capped_by, Some(FetchCap::Objects));
        let Some(next) = page.resume_from() else {
            return Err("capped page must provide resume_from".into());
        };
        assert!(next > cursor);
        cursor = next;
    }

    assert_eq!(pages, 3);
    assert_eq!(collected, snapshot);

    let past_end = serving
        .serve_page(&ctx, &snapshot, 99)
        .map_err(|err| format!("{err:?}"))?;
    assert!(past_end.is_empty());
    assert_eq!(past_end.len(), 0);
    assert!(past_end.is_complete());
    assert!(!past_end.is_capped());
    Ok(())
}

#[test]
fn byte_cap_serves_whole_objects_and_resumes_cleanly() -> TestResult {
    let ceilings = share_limits(10, 90, 100);
    let mut serving = SnapshotServing::new(owner_limits(1_000, 1_000_000, 4), ceilings);
    let snapshot = vec![vec![1u8; 40], vec![2u8; 40], vec![3u8; 40], vec![4u8; 40]];
    let ctx = SnapshotReadContext {
        owner: "owner-c",
        share: "share-3",
        reader: "reader-3",
        owner_tuned_limits: None,
        now_ms: 2_000,
    };

    let first = serving
        .serve_page(&ctx, &snapshot, 0)
        .map_err(|err| format!("{err:?}"))?;
    assert_eq!(first.len(), 2);
    assert!(first.is_capped());
    assert_eq!(first.fetch.capped_by, Some(FetchCap::Bytes));
    assert_eq!(first.resume_from(), Some(2));
    assert_eq!(first.objects, &snapshot[0..2]);

    let second = serving
        .serve_page(&ctx, &snapshot, 2)
        .map_err(|err| format!("{err:?}"))?;
    assert_eq!(second.len(), 2);
    assert!(second.is_complete());
    assert!(!second.is_capped());
    assert_eq!(second.resume_from(), None);
    assert_eq!(second.objects, &snapshot[2..4]);
    Ok(())
}

#[test]
fn concurrency_slots_rate_limits_and_prune_govern_admission() -> TestResult {
    let ceilings = share_limits(10, 10_000, 1);
    let mut serving = SnapshotServing::new(owner_limits(1_000, 1_000_000, 1), ceilings);
    let snapshot = vec![vec![9u8; 8]];

    serving
        .begin_owner_fetch("owner-d")
        .map_err(|err| format!("{err:?}"))?;
    let ctx_t0 = SnapshotReadContext {
        owner: "owner-d",
        share: "share-4",
        reader: "reader-4",
        owner_tuned_limits: None,
        now_ms: 0,
    };
    assert!(matches!(
        serving.serve_page(&ctx_t0, &snapshot, 0),
        Err(ServingRefusal::OwnerConcurrencyExceeded { .. })
    ));

    serving.end_owner_fetch("owner-d");
    // Extra end_owner_fetch is a safe no-op.
    serving.end_owner_fetch("owner-d");

    let first = serving
        .serve_page(&ctx_t0, &snapshot, 0)
        .map_err(|err| format!("{err:?}"))?;
    assert_eq!(first.len(), 1);

    // Second request in the same minute is rate-limited.
    assert!(matches!(
        serving.serve_page(&ctx_t0, &snapshot, 0),
        Err(ServingRefusal::RateLimited { .. })
    ));

    // After the 60s window passes and expired state is pruned, admission resumes.
    let later = 61_000;
    serving.prune(later);
    let ctx_later = SnapshotReadContext {
        now_ms: later,
        ..ctx_t0
    };
    let resumed = serving
        .serve_page(&ctx_later, &snapshot, 0)
        .map_err(|err| format!("{err:?}"))?;
    assert_eq!(resumed.len(), 1);
    Ok(())
}

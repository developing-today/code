//! Integration tests for `id_sync::snapshot_serving` covering O(N) tail-window
//! pagination, exact resume-to-completion partitioning, platform ceiling
//! clamping, concurrency guards, and window pruning.
//!
//! Refs #5802.

use id_sync::serving_limits::{
    FetchCap, OwnerAggregateLimits, ServingRefusal, ShareServingLimits,
};
use id_sync::snapshot_serving::{SnapshotReadContext, SnapshotServing};

#[test]
fn serve_page_reconstructs_full_snapshot_across_resumes_and_oversized_objects(
) -> Result<(), Box<dyn std::error::Error>> {
    let owner_limits = OwnerAggregateLimits {
        max_objects_per_window: 100,
        max_bytes_per_window: 10_000,
        window_ms: 60_000,
        max_concurrent_fetches: 4,
    };
    let ceilings = ShareServingLimits {
        max_objects_per_fetch: 2,
        max_bytes_per_fetch: 10,
        max_requests_per_minute: 20,
    };
    let mut serving = SnapshotServing::new(owner_limits, ceilings);
    assert_eq!(serving.platform_ceilings(), &ceilings);

    // 5 objects, with object #2 larger than max_bytes_per_fetch (10 bytes).
    let snapshot: Vec<Vec<u8>> = vec![
        vec![1_u8; 4],
        vec![2_u8; 4],
        vec![3_u8; 16],
        vec![4_u8; 6],
        vec![5_u8; 6],
    ];

    let mut collected: Vec<Vec<u8>> = Vec::new();
    let mut cursor = 0_u64;
    let mut pages = 0_u32;
    loop {
        let ctx = SnapshotReadContext {
            owner: "owner-cloud",
            share: "share-main",
            reader: "reader-edge-1",
            owner_tuned_limits: None,
            now_ms: 1_000 + u64::from(pages) * 10,
        };
        let page = serving
            .serve_page(&ctx, &snapshot, cursor)
            .map_err(|e| format!("serve_page refused: {e:?}"))?;
        pages += 1;
        for obj in page.objects {
            collected.push(obj.clone());
        }
        if pages == 2 {
            // Page 2 serves the 16-byte oversized object alone, capped by Bytes.
            assert_eq!(page.len(), 1);
            assert!(!page.is_empty());
            assert!(page.is_capped());
            assert_eq!(page.fetch.capped_by, Some(FetchCap::Bytes));
        }
        if page.is_complete() {
            assert_eq!(page.resume_from(), None);
            break;
        }
        let Some(next) = page.resume_from() else {
            return Err("incomplete page missing resume_from".into());
        };
        assert!(next > cursor);
        cursor = next;
    }

    assert_eq!(collected, snapshot);

    // Resuming past the end returns an empty complete page cleanly.
    let end_ctx = SnapshotReadContext {
        owner: "owner-cloud",
        share: "share-main",
        reader: "reader-edge-1",
        owner_tuned_limits: None,
        now_ms: 2_000,
    };
    let tail = serving
        .serve_page(&end_ctx, &snapshot, 999)
        .map_err(|e| format!("serve_page refused: {e:?}"))?;
    assert!(tail.is_empty());
    assert!(tail.is_complete());
    assert!(!tail.is_capped());
    Ok(())
}

#[test]
fn effective_limits_clamp_to_platform_ceilings_and_concurrency_refuses_when_full() {
    let owner_limits = OwnerAggregateLimits {
        max_objects_per_window: 50,
        max_bytes_per_window: 50_000,
        window_ms: 60_000,
        max_concurrent_fetches: 1,
    };
    let ceilings = ShareServingLimits {
        max_objects_per_fetch: 10,
        max_bytes_per_fetch: 1_000,
        max_requests_per_minute: 30,
    };
    let mut serving = SnapshotServing::new(owner_limits, ceilings);

    let tuned = ShareServingLimits {
        max_objects_per_fetch: 99,
        max_bytes_per_fetch: 500,
        max_requests_per_minute: 999,
    };
    let ctx = SnapshotReadContext {
        owner: "owner-1",
        share: "share-1",
        reader: "reader-1",
        owner_tuned_limits: Some(&tuned),
        now_ms: 10_000,
    };
    let eff = serving.effective_limits(&ctx);
    assert_eq!(eff.max_objects_per_fetch, 10);
    assert_eq!(eff.max_bytes_per_fetch, 500);
    assert_eq!(eff.max_requests_per_minute, 30);

    // Holding the single concurrency slot forces serve_page to refuse with OwnerConcurrencyExceeded.
    assert_eq!(serving.begin_owner_fetch("owner-1"), Ok(()));
    let data = vec![vec![0_u8; 8]];
    assert_eq!(
        serving.serve_page(&ctx, &data, 0),
        Err(ServingRefusal::OwnerConcurrencyExceeded)
    );
    serving.end_owner_fetch("owner-1");
    assert!(serving.serve_page(&ctx, &data, 0).is_ok());

    // Pruning after the window elapses completes cleanly.
    serving.prune(10_000 + 60_000);
}

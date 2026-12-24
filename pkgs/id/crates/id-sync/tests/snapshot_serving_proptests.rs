#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for `id_sync::snapshot_serving`.
//!
//! Verifies exact snapshot reconstruction across chunked page-and-resume
//! fetches, atomic oversized-object handling, out-of-range resume clamping,
//! platform-ceiling clamping over owner-tuned limits, and deterministic
//! concurrency/rate/aggregate refusal and prune behavior.

use id_sync::serving_limits::{
    OwnerAggregateLimits, RATE_WINDOW_MS, ServingRefusal, ShareServingLimits,
};
use id_sync::snapshot_serving::{SnapshotReadContext, SnapshotServing};
use proptest::prelude::*;

fn generous_owner_limits() -> OwnerAggregateLimits {
    OwnerAggregateLimits {
        max_objects_per_window: 1_000_000,
        max_bytes_per_window: 100_000_000,
        window_ms: 60_000,
        max_concurrent_fetches: 16,
    }
}

proptest! {
    #[test]
    fn paginated_resume_reconstructs_exact_snapshot_without_loss_or_duplication(
        snapshot in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..=48), 0..=32),
        max_objects in 1_u64..=8,
        max_bytes in 1_u64..=64,
    ) {
        let ceilings = ShareServingLimits {
            max_objects_per_fetch: max_objects,
            max_bytes_per_fetch: max_bytes,
            max_requests_per_minute: 1000,
        };
        let mut serving = SnapshotServing::new(generous_owner_limits(), ceilings);
        let ctx = SnapshotReadContext {
            owner: "owner-a",
            share: "share-1",
            reader: "reader-1",
            owner_tuned_limits: None,
            now_ms: 1_000,
        };

        let mut reconstructed: Vec<Vec<u8>> = Vec::new();
        let mut from = 0_u64;
        let mut steps = 0_usize;

        loop {
            steps += 1;
            prop_assert!(steps <= snapshot.len() + 2);

            let page = serving.serve_page(&ctx, &snapshot, from).unwrap();
            prop_assert_eq!(page.fetch.start, from);
            prop_assert_eq!(
                page.fetch.objects,
                u64::try_from(page.objects.len()).unwrap()
            );
            prop_assert_eq!(
                page.fetch.capped_by.is_some(),
                page.fetch.resume_from.is_some()
            );

            let page_bytes: u64 = page
                .objects
                .iter()
                .map(|obj| u64::try_from(obj.len()).unwrap())
                .sum();
            prop_assert_eq!(page.fetch.bytes, page_bytes);
            prop_assert!(page.fetch.objects <= max_objects);
            if page.objects.len() > 1 {
                prop_assert!(page_bytes <= max_bytes);
            }

            reconstructed.extend(page.objects.iter().cloned());

            match page.fetch.resume_from {
                Some(next) => {
                    prop_assert!(next > from);
                    from = next;
                }
                None => break,
            }
        }

        prop_assert_eq!(reconstructed, snapshot);
    }

    #[test]
    fn out_of_range_resume_serves_empty_complete_page_without_panic(
        snapshot in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..=16), 0..=12),
        extra_offset in 0_u64..=1_000,
    ) {
        let ceilings = ShareServingLimits::v1_defaults();
        let mut serving = SnapshotServing::new(generous_owner_limits(), ceilings);
        let ctx = SnapshotReadContext {
            owner: "owner-b",
            share: "share-2",
            reader: "reader-2",
            owner_tuned_limits: None,
            now_ms: 5_000,
        };
        let from = u64::try_from(snapshot.len())
            .unwrap()
            .saturating_add(extra_offset);
        let page = serving.serve_page(&ctx, &snapshot, from).unwrap();
        prop_assert_eq!(page.fetch.start, from);
        prop_assert_eq!(page.fetch.objects, 0);
        prop_assert_eq!(page.fetch.bytes, 0);
        prop_assert_eq!(page.fetch.capped_by, None);
        prop_assert_eq!(page.fetch.resume_from, None);
        prop_assert!(page.objects.is_empty());
    }

    #[test]
    fn owner_tuned_limits_never_widen_past_platform_ceilings(
        snapshot in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..=20), 2..=20),
        platform_max_objects in 1_u64..=4,
        platform_max_bytes in 4_u64..=40,
        owner_extra_objects in 0_u64..=20,
        owner_extra_bytes in 0_u64..=200,
    ) {
        let ceilings = ShareServingLimits {
            max_objects_per_fetch: platform_max_objects,
            max_bytes_per_fetch: platform_max_bytes,
            max_requests_per_minute: 100,
        };
        let tuned = ShareServingLimits {
            max_objects_per_fetch: platform_max_objects.saturating_add(owner_extra_objects),
            max_bytes_per_fetch: platform_max_bytes.saturating_add(owner_extra_bytes),
            max_requests_per_minute: 500,
        };
        let mut serving = SnapshotServing::new(generous_owner_limits(), ceilings);
        let ctx = SnapshotReadContext {
            owner: "owner-c",
            share: "share-3",
            reader: "reader-3",
            owner_tuned_limits: Some(&tuned),
            now_ms: 10_000,
        };

        let page = serving.serve_page(&ctx, &snapshot, 0).unwrap();
        prop_assert!(page.fetch.objects <= platform_max_objects);
        if page.objects.len() > 1 {
            prop_assert!(page.fetch.bytes <= platform_max_bytes);
        }
    }

    #[test]
    fn concurrency_rate_and_aggregate_refusals_and_prune_invariants(
        max_concurrent in 1_u32..=4,
        max_rpm in 1_u32..=4,
        now_ms in 10_000_u64..=100_000,
    ) {
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 2,
            max_bytes_per_window: 10_000,
            window_ms: 30_000,
            max_concurrent_fetches: max_concurrent,
        };
        let ceilings = ShareServingLimits {
            max_objects_per_fetch: 1,
            max_bytes_per_fetch: 10_000,
            max_requests_per_minute: max_rpm,
        };
        let mut serving = SnapshotServing::new(owner_limits, ceilings);
        let snapshot = vec![vec![1_u8; 4], vec![2_u8; 4], vec![3_u8; 4]];

        // Saturate concurrency slots and verify refusal.
        for _ in 0..max_concurrent {
            serving.begin_owner_fetch("owner-x").unwrap();
        }
        let ctx = SnapshotReadContext {
            owner: "owner-x",
            share: "share-x",
            reader: "reader-x",
            owner_tuned_limits: None,
            now_ms,
        };
        prop_assert_eq!(
            serving.serve_page(&ctx, &snapshot, 0),
            Err(ServingRefusal::OwnerConcurrencyExceeded)
        );

        // Release all slots (plus one extra no-op release).
        for _ in 0..=max_concurrent {
            serving.end_owner_fetch("owner-x");
        }

        // Now verify rate limit and/or aggregate limit behavior deterministically.
        let mut rate_serving = SnapshotServing::new(generous_owner_limits(), ceilings);
        for _ in 0..max_rpm {
            rate_serving.serve_page(&ctx, &snapshot, 0).unwrap();
        }
        let refused = rate_serving.serve_page(&ctx, &snapshot, 0).unwrap_err();
        match refused {
            ServingRefusal::RateLimited { retry_after_ms } => {
                prop_assert!(retry_after_ms > 0);
                prop_assert!(retry_after_ms <= RATE_WINDOW_MS);
            }
            other => prop_assert!(false, "expected RateLimited, got {other:?}"),
        }

        // Advancing past RATE_WINDOW_MS and pruning restores admission.
        let later = now_ms.saturating_add(RATE_WINDOW_MS);
        rate_serving.prune(later);
        let later_ctx = SnapshotReadContext {
            now_ms: later,
            ..ctx
        };
        prop_assert!(rate_serving.serve_page(&later_ctx, &snapshot, 0).is_ok());

        // Verify owner aggregate budget exhaustion and window reset.
        let agg_ceilings = ShareServingLimits {
            max_objects_per_fetch: 1,
            max_bytes_per_fetch: 10_000,
            max_requests_per_minute: 100,
        };
        let mut agg_serving = SnapshotServing::new(owner_limits, agg_ceilings);
        agg_serving.serve_page(&ctx, &snapshot, 0).unwrap();
        agg_serving.serve_page(&ctx, &snapshot, 1).unwrap();
        prop_assert_eq!(
            agg_serving.serve_page(&ctx, &snapshot, 2),
            Err(ServingRefusal::OwnerAggregateExceeded)
        );
        let after_agg = now_ms.saturating_add(owner_limits.window_ms);
        agg_serving.prune(after_agg);
        let after_agg_ctx = SnapshotReadContext {
            now_ms: after_agg,
            ..ctx
        };
        prop_assert!(agg_serving.serve_page(&after_agg_ctx, &snapshot, 2).is_ok());
    }
}

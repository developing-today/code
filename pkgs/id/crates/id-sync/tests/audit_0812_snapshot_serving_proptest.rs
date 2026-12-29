//! Property-based tests for `id_sync::snapshot_serving` paging, resume, clamping, and limit invariants (#4406, #25105).

use id_sync::serving_limits::{
    OwnerAggregateLimits, RATE_WINDOW_MS, ServingRefusal, ShareServingLimits,
};
use id_sync::snapshot_serving::{SnapshotReadContext, SnapshotServing};
use proptest::prelude::*;

fn generous_owner_limits(max_concurrent: u32) -> OwnerAggregateLimits {
    OwnerAggregateLimits {
        max_objects_per_window: 100_000,
        max_bytes_per_window: 100_000_000,
        window_ms: 60_000,
        max_concurrent_fetches: max_concurrent,
    }
}

fn generous_share_limits(max_objects: u64, max_rpm: u32) -> ShareServingLimits {
    ShareServingLimits {
        max_objects_per_fetch: max_objects,
        max_bytes_per_fetch: 10_000_000,
        max_requests_per_minute: max_rpm,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn paged_resume_reconstructs_full_snapshot_in_exact_order(
        objects in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..=32), 1..=24),
        max_objects_per_fetch in 1u64..=8,
        start_ms in 1_000u64..1_000_000,
    ) {
        let ceilings = generous_share_limits(max_objects_per_fetch, 120);
        let mut serving = SnapshotServing::new(generous_owner_limits(4), ceilings);
        let ctx = SnapshotReadContext {
            owner: "owner-a",
            share: "share-1",
            reader: "reader-1",
            owner_tuned_limits: None,
            now_ms: start_ms,
        };

        let mut reconstructed: Vec<Vec<u8>> = Vec::new();
        let mut from = 0u64;
        let mut pages = 0usize;

        loop {
            let Ok(page) = serving.serve_page(&ctx, &objects, from) else {
                return Err(TestCaseError::fail("expected serve_page to succeed"));
            };
            pages += 1;
            prop_assert!(pages <= objects.len() + 1);
            prop_assert_eq!(page.fetch.start, from);
            prop_assert_eq!(page.len(), page.objects.len());
            prop_assert_eq!(page.is_empty(), page.objects.is_empty());

            reconstructed.extend(page.objects.iter().cloned());

            if page.is_complete() {
                prop_assert!(!page.is_capped());
                prop_assert_eq!(page.resume_from(), None);
                break;
            }
            prop_assert!(page.is_capped());
            let Some(next) = page.resume_from() else {
                return Err(TestCaseError::fail("capped page must provide resume_from"));
            };
            prop_assert!(next > from);
            from = next;
        }

        prop_assert_eq!(reconstructed, objects);
    }

    #[test]
    fn exhausted_resume_offset_returns_empty_complete_page(
        objects in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..=16), 0..=12),
        extra_offset in 0u64..=100,
        now_ms in 1_000u64..1_000_000,
    ) {
        let ceilings = generous_share_limits(4, 60);
        let mut serving = SnapshotServing::new(generous_owner_limits(2), ceilings);
        let ctx = SnapshotReadContext {
            owner: "owner-b",
            share: "share-2",
            reader: "reader-2",
            owner_tuned_limits: None,
            now_ms,
        };

        let from = u64::try_from(objects.len())
            .unwrap_or(u64::MAX)
            .saturating_add(extra_offset);
        let Ok(page) = serving.serve_page(&ctx, &objects, from) else {
            return Err(TestCaseError::fail("expected exhausted resume to succeed"));
        };
        prop_assert!(page.is_empty());
        prop_assert_eq!(page.len(), 0);
        prop_assert!(page.is_complete());
        prop_assert!(!page.is_capped());
        prop_assert_eq!(page.resume_from(), None);
        prop_assert_eq!(page.fetch.start, from);
    }

    #[test]
    fn owner_tuned_limits_are_clamped_to_platform_ceilings(
        ceil_obj in 1u64..=5_000,
        ceil_bytes in 1u64..=50_000_000,
        ceil_rpm in 1u32..=120,
        tuned_obj in 1u64..=10_000,
        tuned_bytes in 1u64..=100_000_000,
        tuned_rpm in 1u32..=240,
    ) {
        let ceilings = ShareServingLimits {
            max_objects_per_fetch: ceil_obj,
            max_bytes_per_fetch: ceil_bytes,
            max_requests_per_minute: ceil_rpm,
        };
        let tuned = ShareServingLimits {
            max_objects_per_fetch: tuned_obj,
            max_bytes_per_fetch: tuned_bytes,
            max_requests_per_minute: tuned_rpm,
        };
        let serving = SnapshotServing::new(generous_owner_limits(2), ceilings);
        prop_assert_eq!(serving.platform_ceilings(), &ceilings);

        let ctx = SnapshotReadContext {
            owner: "owner-c",
            share: "share-3",
            reader: "reader-3",
            owner_tuned_limits: Some(&tuned),
            now_ms: 1_000,
        };
        let eff = serving.effective_limits(&ctx);
        prop_assert_eq!(eff.max_objects_per_fetch, tuned_obj.min(ceil_obj));
        prop_assert_eq!(eff.max_bytes_per_fetch, tuned_bytes.min(ceil_bytes));
        prop_assert_eq!(eff.max_requests_per_minute, tuned_rpm.min(ceil_rpm));
    }

    #[test]
    fn concurrency_ceiling_blocks_and_releases_cleanly(
        max_concurrent in 1u32..=4,
    ) {
        let ceilings = generous_share_limits(10, 60);
        let mut serving = SnapshotServing::new(generous_owner_limits(max_concurrent), ceilings);
        let snapshot: Vec<Vec<u8>> = vec![vec![1, 2, 3]];
        let ctx = SnapshotReadContext {
            owner: "owner-d",
            share: "share-4",
            reader: "reader-4",
            owner_tuned_limits: None,
            now_ms: 5_000,
        };

        for _ in 0..max_concurrent {
            prop_assert!(serving.begin_owner_fetch("owner-d").is_ok());
        }

        let blocked = serving.serve_page(&ctx, &snapshot, 0);
        prop_assert!(matches!(
            blocked,
            Err(ServingRefusal::OwnerConcurrencyExceeded { .. })
        ), "expected OwnerConcurrencyExceeded refusal");

        serving.end_owner_fetch("owner-d");
        let Ok(page) = serving.serve_page(&ctx, &snapshot, 0) else {
            return Err(TestCaseError::fail("expected serve_page to succeed after slot release"));
        };
        prop_assert_eq!(page.len(), 1);
        prop_assert!(page.is_complete());
    }

    #[test]
    fn rate_limit_blocks_excess_fetches_and_recovers_after_window(
        max_rpm in 1u32..=5,
        now_ms in 1_000u64..500_000,
    ) {
        let ceilings = generous_share_limits(10, max_rpm);
        let mut serving = SnapshotServing::new(generous_owner_limits(4), ceilings);
        let snapshot: Vec<Vec<u8>> = vec![vec![42; 8]];
        let ctx = SnapshotReadContext {
            owner: "owner-e",
            share: "share-5",
            reader: "reader-5",
            owner_tuned_limits: None,
            now_ms,
        };

        for _ in 0..max_rpm {
            prop_assert!(serving.serve_page(&ctx, &snapshot, 0).is_ok());
        }

        let refused = serving.serve_page(&ctx, &snapshot, 0);
        prop_assert!(matches!(refused, Err(ServingRefusal::RateLimited { .. })), "expected RateLimited refusal");

        let next_window_ms = now_ms.saturating_add(RATE_WINDOW_MS).saturating_add(1);
        serving.prune(next_window_ms);
        let next_ctx = SnapshotReadContext {
            now_ms: next_window_ms,
            ..ctx
        };
        prop_assert!(serving.serve_page(&next_ctx, &snapshot, 0).is_ok());
    }
}

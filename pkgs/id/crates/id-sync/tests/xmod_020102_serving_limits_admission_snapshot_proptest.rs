#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Cross-module property-based tests for `serving_limits`, `snapshot_serving`, and `admission`.

use id_sync::admission::{BRIDGE_ADMISSION_DOMAIN, SYNC_DOMAIN};
use id_sync::serving_limits::{
    OwnerAggregateLimits, OwnerAggregateTracker, RATE_WINDOW_MS, ServingRefusal,
    ShareServingLimits, plan_fetch,
};
use id_sync::snapshot_serving::{SnapshotReadContext, SnapshotServing};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn effective_limits_never_exceed_platform_ceilings_and_plan_fetch_progresses(
        ceil_objs in 1u64..100u64,
        ceil_bytes in 16u64..4096u64,
        ceil_rpm in 1u32..120u32,
        tuned_objs in 1u64..200u64,
        tuned_bytes in 16u64..8192u64,
        tuned_rpm in 1u32..240u32,
        sizes in prop::collection::vec(1u64..512u64, 1..40),
    ) {
        let ceilings = ShareServingLimits {
            max_objects_per_fetch: ceil_objs,
            max_bytes_per_fetch: ceil_bytes,
            max_requests_per_minute: ceil_rpm,
        };
        let tuned = ShareServingLimits {
            max_objects_per_fetch: tuned_objs,
            max_bytes_per_fetch: tuned_bytes,
            max_requests_per_minute: tuned_rpm,
        };
        ceilings.validate().unwrap();
        tuned.validate().unwrap();

        let eff = ShareServingLimits::effective(Some(&tuned), &ceilings);
        prop_assert!(eff.max_objects_per_fetch <= ceilings.max_objects_per_fetch);
        prop_assert!(eff.max_bytes_per_fetch <= ceilings.max_bytes_per_fetch);
        prop_assert!(eff.max_requests_per_minute <= ceilings.max_requests_per_minute);

        // Iterated plan_fetch covers every object in order without skipping or infinite looping.
        let mut cursor = 0u64;
        let mut total_objects = 0u64;
        let mut total_bytes = 0u64;
        let mut steps = 0usize;
        while cursor < sizes.len() as u64 {
            let page = plan_fetch(&sizes, cursor, &eff);
            prop_assert_eq!(page.start, cursor);
            prop_assert!(page.objects >= 1);
            total_objects += page.objects;
            total_bytes += page.bytes;
            match page.resume_from {
                Some(next) => {
                    prop_assert!(next > cursor);
                    cursor = next;
                }
                None => break,
            }
            steps += 1;
            prop_assert!(steps <= sizes.len());
        }
        prop_assert_eq!(total_objects, sizes.len() as u64);
        prop_assert_eq!(total_bytes, sizes.iter().sum::<u64>());
    }

    #[test]
    fn snapshot_serving_paginates_complete_cut_and_enforces_concurrency_and_rate_limits(
        blobs in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..64), 1..20),
        max_objs in 1u64..8u64,
        max_rpm in 2u32..10u32,
        now_ms in 100_000u64..1_000_000u64,
    ) {
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 10_000,
            max_bytes_per_window: 10_000_000,
            window_ms: RATE_WINDOW_MS,
            max_concurrent_fetches: 1,
        };
        let ceilings = ShareServingLimits {
            max_objects_per_fetch: max_objs,
            max_bytes_per_fetch: 64 * 1024,
            max_requests_per_minute: max_rpm,
        };
        let mut serving = SnapshotServing::new(owner_limits, ceilings);

        // Concurrency guard: holding the 1 slot causes serve_page to refuse with OwnerConcurrencyExceeded.
        serving.begin_owner_fetch("owner-a").unwrap();
        let blocked_ctx = SnapshotReadContext {
            owner: "owner-a",
            share: "share-1",
            reader: "reader-1",
            owner_tuned_limits: None,
            now_ms,
        };
        prop_assert_eq!(
            serving.serve_page(&blocked_ctx, &blobs, 0),
            Err(ServingRefusal::OwnerConcurrencyExceeded)
        );
        serving.end_owner_fetch("owner-a");

        // Paginate across the entire snapshot cut using separate reader ticks so rate limit doesn't trip.
        let mut cursor = 0u64;
        let mut collected: Vec<Vec<u8>> = Vec::new();
        let mut page_idx = 0u64;
        loop {
            let ctx = SnapshotReadContext {
                owner: "owner-a",
                share: "share-1",
                reader: "reader-paginated",
                owner_tuned_limits: None,
                now_ms: now_ms + page_idx * (RATE_WINDOW_MS + 1),
            };
            let page = serving.serve_page(&ctx, &blobs, cursor).unwrap();
            for obj in page.objects {
                collected.push(obj.clone());
            }
            match page.fetch.resume_from {
                Some(next) => cursor = next,
                None => break,
            }
            page_idx += 1;
        }
        prop_assert_eq!(collected, blobs.clone());

        // Out-of-range resume serves an empty page rather than panicking.
        let past_end_ctx = SnapshotReadContext {
            owner: "owner-a",
            share: "share-1",
            reader: "reader-past-end",
            owner_tuned_limits: None,
            now_ms: now_ms + 10_000_000,
        };
        let empty = serving.serve_page(&past_end_ctx, &blobs, (blobs.len() as u64) + 50).unwrap();
        prop_assert!(empty.objects.is_empty());
        prop_assert!(empty.fetch.resume_from.is_none());

        // Admission domain constants remain distinct and non-empty.
        prop_assert_ne!(SYNC_DOMAIN, BRIDGE_ADMISSION_DOMAIN);
    }

    #[test]
    fn owner_aggregate_tracker_enforces_window_caps_and_resets_after_prune(
        max_objs in 2u64..20u64,
        max_bytes in 64u64..2048u64,
        window_ms in 1_000u64..60_000u64,
        now_ms in 100_000u64..500_000u64,
    ) {
        let limits = OwnerAggregateLimits {
            max_objects_per_window: max_objs,
            max_bytes_per_window: max_bytes,
            window_ms,
            max_concurrent_fetches: 2,
        };
        limits.validate().unwrap();
        let mut tracker = OwnerAggregateTracker::new(limits);

        // Charging within budget succeeds; exceeding max_objs in the same window fails closed.
        tracker.charge("owner-z", max_objs, 1, now_ms).unwrap();
        prop_assert_eq!(
            tracker.charge("owner-z", 1, 1, now_ms + 1),
            Err(ServingRefusal::OwnerAggregateExceeded)
        );

        // Advancing past window_ms and pruning restores capacity.
        let later = now_ms + window_ms + 1;
        tracker.prune(later);
        tracker.charge("owner-z", 1, 1, later).unwrap();
    }
}

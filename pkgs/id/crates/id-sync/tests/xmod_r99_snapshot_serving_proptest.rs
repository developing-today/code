//! Property-based tests for `id_sync::snapshot_serving`.
//!
//! Covers lossless page-and-resume reconstruction across arbitrary snapshot
//! object sizes, platform ceiling clamping in `effective_limits`, concurrency
//! slot enforcement and release on refusal, and past-end cursor handling.
//!
//! Refs #4406, #5800, #5802.

use id_sync::serving_limits::{OwnerAggregateLimits, ServingRefusal, ShareServingLimits};
use id_sync::snapshot_serving::{SnapshotReadContext, SnapshotServing};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Iterating `serve_page` via `resume_from()` reconstructs the exact
    /// snapshot slice sequence with zero gaps or overlaps.
    #[test]
    fn prop_snapshot_serving_lossless_pagination_and_exact_concatenation(
        objects in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..96), 0..32),
        max_objects in 1u64..=8,
        max_bytes in 1u64..=128,
    ) {
        let ceilings = ShareServingLimits {
            max_objects_per_fetch: max_objects,
            max_bytes_per_fetch: max_bytes,
            max_requests_per_minute: 128,
        };
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 10_000,
            max_bytes_per_window: 10_000_000,
            window_ms: 60_000,
            max_concurrent_fetches: 4,
        };
        let mut serving = SnapshotServing::new(owner_limits, ceilings);
        let ctx = SnapshotReadContext {
            owner: "owner-1",
            share: "share-1",
            reader: "reader-1",
            owner_tuned_limits: None,
            now_ms: 1_000,
        };

        let mut reconstructed: Vec<Vec<u8>> = Vec::new();
        let mut cursor = 0u64;
        let max_steps = objects.len().saturating_add(1);
        let mut steps = 0usize;

        loop {
            steps += 1;
            prop_assert!(steps <= max_steps, "serve_page pagination did not terminate");
            let Ok(page) = serving.serve_page(&ctx, &objects, cursor) else {
                prop_assert!(false, "serve_page refused under generous budget");
                return Ok(());
            };
            prop_assert_eq!(page.fetch.start, cursor);
            prop_assert_eq!(page.len() as u64, page.fetch.objects);
            prop_assert_eq!(page.is_empty(), page.objects.is_empty());
            prop_assert_eq!(page.is_complete(), page.resume_from().is_none());
            prop_assert_eq!(page.is_capped(), page.resume_from().is_some());

            for obj in page.objects {
                reconstructed.push(obj.clone());
            }

            if let Some(next) = page.resume_from() {
                prop_assert!(next > cursor);
                cursor = next;
            } else {
                break;
            }
        }

        prop_assert_eq!(reconstructed, objects);
    }

    /// `effective_limits` clamps any owner tuning to `platform_ceilings()` and
    /// returns `platform_ceilings()` when `owner_tuned_limits` is `None`.
    #[test]
    fn prop_effective_limits_never_exceed_platform_ceilings(
        ceil_objs in 1u64..=1_000,
        ceil_bytes in 1u64..=100_000,
        ceil_rpm in 1u32..=120,
        tuned_objs in 1u64..=2_000,
        tuned_bytes in 1u64..=200_000,
        tuned_rpm in 1u32..=240,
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
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 10_000,
            max_bytes_per_window: 10_000_000,
            window_ms: 60_000,
            max_concurrent_fetches: 4,
        };
        let serving = SnapshotServing::new(owner_limits, ceilings);
        prop_assert_eq!(*serving.platform_ceilings(), ceilings);

        let ctx_none = SnapshotReadContext {
            owner: "o",
            share: "s",
            reader: "r",
            owner_tuned_limits: None,
            now_ms: 0,
        };
        let defaults = ShareServingLimits::v1_defaults();
        let expected = ShareServingLimits {
            max_objects_per_fetch: defaults.max_objects_per_fetch.min(ceilings.max_objects_per_fetch),
            max_bytes_per_fetch: defaults.max_bytes_per_fetch.min(ceilings.max_bytes_per_fetch),
            max_requests_per_minute: defaults.max_requests_per_minute.min(ceilings.max_requests_per_minute),
        };
        prop_assert_eq!(serving.effective_limits(&ctx_none), expected);

        let ctx_tuned = SnapshotReadContext {
            owner: "o",
            share: "s",
            reader: "r",
            owner_tuned_limits: Some(&tuned),
            now_ms: 0,
        };
        let eff = serving.effective_limits(&ctx_tuned);
        prop_assert!(eff.max_objects_per_fetch <= ceilings.max_objects_per_fetch);
        prop_assert!(eff.max_bytes_per_fetch <= ceilings.max_bytes_per_fetch);
        prop_assert!(eff.max_requests_per_minute <= ceilings.max_requests_per_minute);
    }

    /// Exhausting `max_concurrent_fetches` refuses `serve_page` with
    /// `OwnerConcurrencyExceeded`, and releasing a slot restores admission.
    #[test]
    fn prop_concurrency_ceiling_refuses_and_releases_cleanly(
        max_conc in 1u32..=6,
    ) {
        let ceilings = ShareServingLimits {
            max_objects_per_fetch: 10,
            max_bytes_per_fetch: 1_024,
            max_requests_per_minute: 60,
        };
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 100,
            max_bytes_per_window: 100_000,
            window_ms: 60_000,
            max_concurrent_fetches: max_conc,
        };
        let mut serving = SnapshotServing::new(owner_limits, ceilings);
        let snapshot = vec![vec![1u8, 2, 3]];
        let ctx = SnapshotReadContext {
            owner: "owner-c",
            share: "share-c",
            reader: "reader-c",
            owner_tuned_limits: None,
            now_ms: 500,
        };

        for _ in 0..max_conc {
            prop_assert_eq!(serving.begin_owner_fetch("owner-c"), Ok(()));
        }
        prop_assert_eq!(
            serving.serve_page(&ctx, &snapshot, 0),
            Err(ServingRefusal::OwnerConcurrencyExceeded)
        );

        serving.end_owner_fetch("owner-c");
        prop_assert!(serving.serve_page(&ctx, &snapshot, 0).is_ok());
        // Prune is a safe state-bounding operation.
        serving.prune(120_000);
    }

    /// A `from` cursor at or past `snapshot.len()` (including `u64::MAX`) returns
    /// an empty, complete, uncapped page without panicking.
    #[test]
    fn prop_past_end_from_returns_empty_complete_page(
        objects in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..16), 0..10),
        extra in 0u64..=100,
    ) {
        let ceilings = ShareServingLimits::v1_defaults();
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 1_000,
            max_bytes_per_window: 1_000_000,
            window_ms: 60_000,
            max_concurrent_fetches: 4,
        };
        let mut serving = SnapshotServing::new(owner_limits, ceilings);
        let ctx = SnapshotReadContext {
            owner: "owner-end",
            share: "share-end",
            reader: "reader-end",
            owner_tuned_limits: None,
            now_ms: 1_000,
        };

        let past = (objects.len() as u64).saturating_add(extra);
        let Ok(page) = serving.serve_page(&ctx, &objects, past) else {
            prop_assert!(false, "serve_page failed on past-end cursor");
            return Ok(());
        };
        prop_assert!(page.is_empty());
        prop_assert!(page.is_complete());
        prop_assert!(!page.is_capped());
        prop_assert_eq!(page.resume_from(), None);

        let Ok(max_page) = serving.serve_page(&ctx, &objects, u64::MAX) else {
            prop_assert!(false, "serve_page failed on u64::MAX cursor");
            return Ok(());
        };
        prop_assert!(max_page.is_empty());
        prop_assert!(max_page.is_complete());
    }
}

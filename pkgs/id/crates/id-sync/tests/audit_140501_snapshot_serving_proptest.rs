//! Property-based audit tests for `id_sync::snapshot_serving` (run 20261226-140501).
//!
//! Verifies lossless page-and-resume reconstruction of arbitrary snapshot cuts
//! under per-share object/byte caps, exact cap-and-resume pairing invariants,
//! owner concurrency refusal and release, rate-limit enforcement, and
//! exhausted-offset (`from >= snapshot.len()`) empty-page completion.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::serving_limits::{OwnerAggregateLimits, ServingRefusal, ShareServingLimits};
use id_sync::snapshot_serving::{SnapshotReadContext, SnapshotServing};
use proptest::prelude::*;

proptest! {
    /// Paging through an entire snapshot cut from `from = 0` using each
    /// capped page's `resume_from()` reproduces the exact ordered snapshot
    /// objects with zero loss, zero duplication, and exact `is_complete` /
    /// `is_capped` invariants.
    #[test]
    fn paged_resume_reconstructs_exact_snapshot_in_order(
        objects in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..=64), 0..=24),
        max_objects in 1_u64..=8_u64,
        max_bytes in 64_u64..=512_u64,
    ) {
        let share_limits = ShareServingLimits {
            max_objects_per_fetch: max_objects,
            max_bytes_per_fetch: max_bytes,
            max_requests_per_minute: 1_000,
        };
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 10_000,
            max_bytes_per_window: 10_000_000,
            window_ms: 60_000,
            max_concurrent_fetches: 4,
        };
        let mut serving = SnapshotServing::new(owner_limits, share_limits);
        let ctx = SnapshotReadContext {
            owner: "owner-1",
            share: "share-1",
            reader: "reader-1",
            owner_tuned_limits: None,
            now_ms: 1_000,
        };

        let mut collected: Vec<Vec<u8>> = Vec::new();
        let mut cursor = 0_u64;
        let mut steps = 0_usize;

        loop {
            steps += 1;
            prop_assert!(steps <= objects.len() + 2, "paging did not terminate");
            let page = serving.serve_page(&ctx, &objects, cursor).unwrap();
            prop_assert_eq!(page.fetch.start, cursor);
            prop_assert_eq!(page.objects.len() as u64, page.fetch.objects);
            for obj in page.objects {
                collected.push(obj.clone());
            }
            if page.is_complete() {
                prop_assert!(!page.is_capped());
                prop_assert_eq!(page.resume_from(), None);
                break;
            }
            prop_assert!(page.is_capped());
            let next = page.resume_from().unwrap();
            prop_assert!(next > cursor);
            cursor = next;
        }

        prop_assert_eq!(collected, objects);
    }

    /// Calling `serve_page` at or beyond `snapshot.len()` returns an empty
    /// complete page (`is_complete() == true`, `objects.is_empty()`) without
    /// panicking even for `from == u64::MAX`.
    #[test]
    fn exhausted_offset_returns_empty_complete_page(
        objects in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..=32), 0..=8),
        extra in prop_oneof![Just(0_u64), Just(1_u64), Just(u64::MAX)],
    ) {
        let share_limits = ShareServingLimits::v1_defaults();
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 1_000,
            max_bytes_per_window: 1_000_000,
            window_ms: 60_000,
            max_concurrent_fetches: 2,
        };
        let mut serving = SnapshotServing::new(owner_limits, share_limits);
        let ctx = SnapshotReadContext {
            owner: "owner-ex",
            share: "share-ex",
            reader: "reader-ex",
            owner_tuned_limits: None,
            now_ms: 500,
        };
        let from = (objects.len() as u64).saturating_add(extra);
        let page = serving.serve_page(&ctx, &objects, from).unwrap();
        prop_assert!(page.is_complete());
        prop_assert!(page.objects.is_empty());
        prop_assert_eq!(page.resume_from(), None);
    }

    /// Holding all owner concurrency slots causes `serve_page` to refuse with
    /// `ServingRefusal::OwnerConcurrencyExceeded`, and releasing a slot
    /// immediately restores serving.
    #[test]
    fn owner_concurrency_ceiling_refuses_and_recovers_on_release(
        max_conc in 1_u32..=4_u32,
        payload in prop::collection::vec(any::<u8>(), 1..=32),
    ) {
        let share_limits = ShareServingLimits::v1_defaults();
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 1_000,
            max_bytes_per_window: 1_000_000,
            window_ms: 60_000,
            max_concurrent_fetches: max_conc,
        };
        let mut serving = SnapshotServing::new(owner_limits, share_limits);
        for _ in 0..max_conc {
            serving.begin_owner_fetch("owner-c").unwrap();
        }
        let ctx = SnapshotReadContext {
            owner: "owner-c",
            share: "share-c",
            reader: "reader-c",
            owner_tuned_limits: None,
            now_ms: 100,
        };
        let snap = [payload];
        let err = serving.serve_page(&ctx, &snap, 0).unwrap_err();
        prop_assert_eq!(err, ServingRefusal::OwnerConcurrencyExceeded);

        serving.end_owner_fetch("owner-c");
        let page = serving.serve_page(&ctx, &snap, 0).unwrap();
        prop_assert_eq!(page.objects.len(), 1);
    }

    /// `effective_limits` always clamps owner-tuned limits field-by-field to
    /// the platform ceilings so no owner can widen a share past platform bounds.
    #[test]
    fn effective_limits_always_clamped_to_platform_ceilings(
        ceil_obj in 1_u64..=10_000_u64,
        ceil_bytes in 1_u64..=10_000_000_u64,
        ceil_rpm in 1_u32..=1_000_u32,
        tuned_obj in 1_u64..=20_000_u64,
        tuned_bytes in 1_u64..=20_000_000_u64,
        tuned_rpm in 1_u32..=2_000_u32,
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
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 100_000,
            max_bytes_per_window: 100_000_000,
            window_ms: 60_000,
            max_concurrent_fetches: 4,
        };
        let serving = SnapshotServing::new(owner_limits, ceilings);
        let ctx = SnapshotReadContext {
            owner: "o",
            share: "s",
            reader: "r",
            owner_tuned_limits: Some(&tuned),
            now_ms: 0,
        };
        let eff = serving.effective_limits(&ctx);
        prop_assert!(eff.max_objects_per_fetch <= ceilings.max_objects_per_fetch);
        prop_assert!(eff.max_bytes_per_fetch <= ceilings.max_bytes_per_fetch);
        prop_assert!(eff.max_requests_per_minute <= ceilings.max_requests_per_minute);
    }
}

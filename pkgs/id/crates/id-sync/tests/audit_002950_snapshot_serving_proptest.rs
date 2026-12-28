//! Property-based tests for `id_sync::snapshot_serving`.
//!
//! Covers exact multi-page snapshot reassembly via `serve_page`,
//! `effective_limits` clamping to `platform_ceilings`, out-of-bounds
//! resume offsets, owner concurrency slot bounds, and `prune`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::serving_limits::{OwnerAggregateLimits, ServingRefusal, ShareServingLimits};
use id_sync::snapshot_serving::{SnapshotReadContext, SnapshotServing};
use proptest::prelude::*;

proptest! {
    #[test]
    fn serve_page_reassembles_full_snapshot_exactly_in_order(
        objects in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..64), 0..48),
        max_objects in 1u64..12,
        max_bytes in 1u64..256,
        now_ms in 0u64..u64::MAX / 2,
    ) {
        let ceilings = ShareServingLimits {
            max_objects_per_fetch: max_objects,
            max_bytes_per_fetch: max_bytes,
            max_requests_per_minute: 1_000,
        };
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 100_000,
            max_bytes_per_window: 100_000_000,
            window_ms: 60_000,
            max_concurrent_fetches: 4,
        };
        let mut serving = SnapshotServing::new(owner_limits, ceilings);
        prop_assert_eq!(serving.platform_ceilings(), &ceilings);

        let ctx = SnapshotReadContext {
            owner: "owner-1",
            share: "share-1",
            reader: "reader-1",
            owner_tuned_limits: None,
            now_ms,
        };

        let mut cursor = 0u64;
        let mut collected: Vec<Vec<u8>> = Vec::new();
        loop {
            let page = serving.serve_page(&ctx, &objects, cursor).unwrap();
            prop_assert_eq!(page.fetch.start, cursor);
            prop_assert_eq!(page.len(), usize::try_from(page.fetch.objects).unwrap());
            prop_assert_eq!(page.is_empty(), page.objects.is_empty());
            prop_assert_eq!(page.is_capped(), page.fetch.capped_by.is_some());
            prop_assert_eq!(page.is_complete(), !page.is_capped());
            prop_assert_eq!(page.resume_from(), page.fetch.resume_from);

            collected.extend(page.objects.iter().cloned());

            if let Some(next) = page.resume_from() {
                prop_assert!(page.is_capped());
                prop_assert!(!page.is_empty());
                prop_assert!(next > cursor);
                cursor = next;
            } else {
                prop_assert!(page.is_complete());
                break;
            }
        }

        prop_assert_eq!(&collected, &objects);

        // Resuming past the end of the snapshot returns an empty complete page.
        let past_end = u64::try_from(collected.len()).unwrap().saturating_add(5);
        let tail = serving.serve_page(&ctx, &collected, past_end).unwrap();
        prop_assert!(tail.is_empty());
        prop_assert!(tail.is_complete());
        prop_assert_eq!(tail.resume_from(), None);
    }

    #[test]
    fn effective_limits_always_clamp_to_platform_ceilings(
        ceil_objs in 1u64..10_000,
        ceil_bytes in 1u64..1_000_000,
        ceil_rpm in 1u32..1_000,
        tuned_objs in 1u64..20_000,
        tuned_bytes in 1u64..2_000_000,
        tuned_rpm in 1u32..2_000,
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
            max_objects_per_window: 100_000,
            max_bytes_per_window: 100_000_000,
            window_ms: 60_000,
            max_concurrent_fetches: 2,
        };
        let serving = SnapshotServing::new(owner_limits, ceilings);
        let ctx = SnapshotReadContext {
            owner: "owner-a",
            share: "share-a",
            reader: "reader-a",
            owner_tuned_limits: Some(&tuned),
            now_ms: 100,
        };
        let eff = serving.effective_limits(&ctx);
        prop_assert_eq!(eff.max_objects_per_fetch, tuned_objs.min(ceil_objs));
        prop_assert_eq!(eff.max_bytes_per_fetch, tuned_bytes.min(ceil_bytes));
        prop_assert_eq!(eff.max_requests_per_minute, tuned_rpm.min(ceil_rpm));
    }

    #[test]
    fn owner_concurrency_enforces_cap_and_releases_cleanly(
        cap in 1u32..8,
        now_ms in 0u64..u64::MAX / 2,
    ) {
        let ceilings = ShareServingLimits::v1_defaults();
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 100,
            max_bytes_per_window: 10_000,
            window_ms: 60_000,
            max_concurrent_fetches: cap,
        };
        let mut serving = SnapshotServing::new(owner_limits, ceilings);

        for _ in 0..cap {
            prop_assert_eq!(serving.begin_owner_fetch("owner-x"), Ok(()));
        }
        prop_assert_eq!(
            serving.begin_owner_fetch("owner-x"),
            Err(ServingRefusal::OwnerConcurrencyExceeded)
        );

        let ctx = SnapshotReadContext {
            owner: "owner-x",
            share: "share-x",
            reader: "reader-x",
            owner_tuned_limits: None,
            now_ms,
        };
        let snap = [b"hello".as_slice()];
        prop_assert_eq!(
            serving.serve_page(&ctx, &snap, 0),
            Err(ServingRefusal::OwnerConcurrencyExceeded)
        );

        // Releasing one slot allows serve_page to succeed and return the slot.
        serving.end_owner_fetch("owner-x");
        let page = serving.serve_page(&ctx, &snap, 0).unwrap();
        prop_assert_eq!(page.len(), 1);
        prop_assert!(page.is_complete());

        for _ in 1..cap {
            serving.end_owner_fetch("owner-x");
        }
        // Extra end_owner_fetch is a safe no-op.
        serving.end_owner_fetch("owner-x");
        serving.prune(now_ms.saturating_add(60_000));
    }
}

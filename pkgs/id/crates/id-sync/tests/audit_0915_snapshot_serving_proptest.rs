//! Property-based audit suite for `id_sync::snapshot_serving` (#4406, #25105).
//!
//! Covers:
//! - Lossless page-and-resume reconstruction of arbitrary snapshot cuts.
//! - `effective_limits` clamping against `platform_ceilings`.
//! - Out-of-range and `u64::MAX` resume offsets returning empty complete pages.
//! - Owner concurrency slot enforcement, leak-free release on admitted/refused
//!   fetches, idempotent `end_owner_fetch`, and `prune` determinism.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::serving_limits::{OwnerAggregateLimits, ShareServingLimits};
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

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn lossless_page_and_resume_reconstructs_full_snapshot(
        snapshot in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..=32), 0..=24),
        max_objects in 1_u64..=6_u64,
        max_bytes in 32_u64..=128_u64,
        now_ms in 1_000_u64..=1_000_000_u64,
    ) {
        let ceilings = ShareServingLimits {
            max_objects_per_fetch: max_objects,
            max_bytes_per_fetch: max_bytes,
            max_requests_per_minute: 10_000,
        };
        let mut serving = SnapshotServing::new(generous_owner_limits(4), ceilings);
        prop_assert_eq!(serving.platform_ceilings(), &ceilings);

        let ctx = SnapshotReadContext {
            owner: "owner-1",
            share: "share-1",
            reader: "reader-1",
            owner_tuned_limits: None,
            now_ms,
        };

        let mut reconstructed: Vec<Vec<u8>> = Vec::new();
        let mut cursor = 0_u64;
        let mut steps = 0_usize;

        loop {
            steps += 1;
            prop_assert!(steps <= snapshot.len() + 2, "paging must terminate");

            let page = serving.serve_page(&ctx, &snapshot, cursor).unwrap();
            prop_assert_eq!(page.len(), page.objects.len());
            prop_assert_eq!(page.is_empty(), page.objects.is_empty());
            prop_assert_eq!(page.fetch.start, cursor);
            prop_assert_eq!(page.is_capped(), page.resume_from().is_some());
            prop_assert_eq!(page.is_complete(), !page.is_capped());

            let page_bytes: u64 = page
                .objects
                .iter()
                .map(|o| u64::try_from(o.len()).unwrap())
                .sum();
            prop_assert!(u64::try_from(page.len()).unwrap() <= max_objects);
            prop_assert!(page_bytes <= max_bytes);

            reconstructed.extend(page.objects.iter().cloned());

            match page.resume_from() {
                Some(next) => {
                    prop_assert!(page.is_capped());
                    prop_assert!(!page.is_complete());
                    prop_assert!(next > cursor, "resume cursor must advance strictly");
                    cursor = next;
                }
                None => {
                    prop_assert!(page.is_complete());
                    prop_assert!(!page.is_capped());
                    break;
                }
            }
        }

        prop_assert_eq!(reconstructed, snapshot);
    }

    #[test]
    fn effective_limits_clamps_owner_tuning_to_platform_ceilings(
        plat_objs in 1_u64..=1_000_u64,
        plat_bytes in 1_u64..=1_000_000_u64,
        plat_rpm in 1_u32..=1_000_u32,
        tuned_objs in 1_u64..=2_000_u64,
        tuned_bytes in 1_u64..=2_000_000_u64,
        tuned_rpm in 1_u32..=2_000_u32,
    ) {
        let ceilings = ShareServingLimits {
            max_objects_per_fetch: plat_objs,
            max_bytes_per_fetch: plat_bytes,
            max_requests_per_minute: plat_rpm,
        };
        let tuned = ShareServingLimits {
            max_objects_per_fetch: tuned_objs,
            max_bytes_per_fetch: tuned_bytes,
            max_requests_per_minute: tuned_rpm,
        };
        let serving = SnapshotServing::new(generous_owner_limits(4), ceilings);

        let ctx_none = SnapshotReadContext {
            owner: "owner",
            share: "share",
            reader: "reader",
            owner_tuned_limits: None,
            now_ms: 0,
        };
        // Current contract (`ShareServingLimits::effective`,
        // serving_limits.rs): with no owner tuning the base is the v1
        // defaults, NOT the platform ceilings — the result is the v1
        // defaults clamped field-by-field to the ceilings.
        let defaults = ShareServingLimits::v1_defaults();
        prop_assert_eq!(
            serving.effective_limits(&ctx_none),
            ShareServingLimits {
                max_objects_per_fetch: defaults.max_objects_per_fetch.min(plat_objs),
                max_bytes_per_fetch: defaults.max_bytes_per_fetch.min(plat_bytes),
                max_requests_per_minute: defaults.max_requests_per_minute.min(plat_rpm),
            }
        );

        let ctx_tuned = SnapshotReadContext {
            owner_tuned_limits: Some(&tuned),
            ..ctx_none
        };
        let eff = serving.effective_limits(&ctx_tuned);
        prop_assert_eq!(eff.max_objects_per_fetch, tuned_objs.min(plat_objs));
        prop_assert_eq!(eff.max_bytes_per_fetch, tuned_bytes.min(plat_bytes));
        prop_assert_eq!(eff.max_requests_per_minute, tuned_rpm.min(plat_rpm));
    }

    #[test]
    fn out_of_range_and_u64_max_offsets_return_empty_complete_page(
        snapshot in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..=16), 0..=10),
        extra_offset in 0_u64..=100_u64,
        now_ms in 0_u64..=1_000_000_u64,
    ) {
        let ceilings = ShareServingLimits::v1_defaults();
        let mut serving = SnapshotServing::new(generous_owner_limits(4), ceilings);
        let ctx = SnapshotReadContext {
            owner: "owner-oob",
            share: "share-oob",
            reader: "reader-oob",
            owner_tuned_limits: None,
            now_ms,
        };

        let at_end = u64::try_from(snapshot.len()).unwrap().saturating_add(extra_offset);
        for offset in [at_end, u64::MAX] {
            let page = serving.serve_page(&ctx, &snapshot, offset).unwrap();
            prop_assert!(page.is_empty());
            prop_assert_eq!(page.len(), 0);
            prop_assert!(page.is_complete());
            prop_assert!(!page.is_capped());
            prop_assert_eq!(page.resume_from(), None);
            prop_assert_eq!(page.fetch.start, offset);
        }
    }

    #[test]
    fn owner_concurrency_slots_enforced_and_released_cleanly(
        max_conc in 1_u32..=4_u32,
        now_ms in 1_000_u64..=500_000_u64,
    ) {
        let ceilings = ShareServingLimits::v1_defaults();
        let mut serving = SnapshotServing::new(generous_owner_limits(max_conc), ceilings);
        let snapshot: Vec<Vec<u8>> = vec![b"alpha".to_vec(), b"beta".to_vec()];
        let ctx = SnapshotReadContext {
            owner: "owner-conc",
            share: "share-conc",
            reader: "reader-conc",
            owner_tuned_limits: None,
            now_ms,
        };

        // Ending an unbegun fetch is a safe no-op.
        serving.end_owner_fetch(ctx.owner);

        // Fill all concurrency slots externally.
        for _ in 0..max_conc {
            prop_assert!(serving.begin_owner_fetch(ctx.owner).is_ok());
        }

        // Next serve_page must be refused without leaking slots.
        let err = serving.serve_page(&ctx, &snapshot, 0).unwrap_err();
        prop_assert!(!err.name().is_empty());
        prop_assert!(!err.is_rate_limited());

        // Release one slot: serve_page now succeeds and releases its own slot.
        serving.end_owner_fetch(ctx.owner);
        let page = serving.serve_page(&ctx, &snapshot, 0).unwrap();
        prop_assert_eq!(page.objects, snapshot.as_slice());

        // Release remaining slots, prune, and verify all `max_conc` slots are available again.
        for _ in 1..max_conc {
            serving.end_owner_fetch(ctx.owner);
        }
        serving.prune(now_ms.saturating_add(120_000));
        for _ in 0..max_conc {
            prop_assert!(serving.begin_owner_fetch(ctx.owner).is_ok());
        }
        for _ in 0..max_conc {
            serving.end_owner_fetch(ctx.owner);
        }
    }
}

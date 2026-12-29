#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Cross-module property-based invariants for `serving_limits`,
//! `snapshot_serving`, and `receive_budget`.

use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};
use id_sync::serving_limits::{
    OwnerAggregateLimits, ServingRefusal, ShareServingLimits, plan_fetch,
};
use id_sync::snapshot_serving::{SnapshotReadContext, SnapshotServing};
use proptest::prelude::*;

proptest! {
    #[test]
    fn prop_effective_limits_clamp_to_platform_ceilings_and_plan_fetch_bounds(
        obj_sizes in prop::collection::vec(1_u64..256, 1..25),
        tuned_objs in 1_u64..30,
        tuned_bytes in 64_u64..2_048,
        plat_objs in 1_u64..30,
        plat_bytes in 64_u64..2_048,
        from in 0_u64..30,
    ) {
        let tuned = ShareServingLimits {
            max_objects_per_fetch: tuned_objs,
            max_bytes_per_fetch: tuned_bytes,
            max_requests_per_minute: 30,
        };
        let ceiling = ShareServingLimits {
            max_objects_per_fetch: plat_objs,
            max_bytes_per_fetch: plat_bytes,
            max_requests_per_minute: 20,
        };
        prop_assert!(tuned.validate().is_ok());
        prop_assert!(ceiling.validate().is_ok());

        let effective = ShareServingLimits::effective(Some(&tuned), &ceiling);
        prop_assert!(effective.max_objects_per_fetch <= ceiling.max_objects_per_fetch);
        prop_assert!(effective.max_bytes_per_fetch <= ceiling.max_bytes_per_fetch);
        prop_assert!(effective.max_requests_per_minute <= ceiling.max_requests_per_minute);

        let page = plan_fetch(&obj_sizes, from, &effective);
        prop_assert_eq!(page.start, from);
        prop_assert!(page.objects <= effective.max_objects_per_fetch);
        if page.objects > 1 {
            prop_assert!(page.bytes <= effective.max_bytes_per_fetch);
        }
        if let Some(resume) = page.resume_from {
            prop_assert_eq!(resume, from + page.objects);
            prop_assert!(page.capped_by.is_some());
        }
    }

    #[test]
    fn prop_snapshot_serving_pagination_feeds_receive_budget_conservatively(
        lengths in prop::collection::vec(4_usize..64, 1..16),
        page_max_objs in 1_u64..6,
        page_max_bytes in 32_u64..512,
        recv_max_objs in 1_u64..20,
        recv_max_bytes in 32_u64..1_024,
    ) {
        let snapshot: Vec<Vec<u8>> = lengths
            .iter()
            .enumerate()
            .map(|(idx, &len)| vec![u8::try_from(idx % 251).unwrap_or(1); len])
            .collect();

        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 1_000,
            max_bytes_per_window: 1_000_000,
            window_ms: 60_000,
            max_concurrent_fetches: 4,
        };
        prop_assert!(owner_limits.validate().is_ok());

        let platform = ShareServingLimits {
            max_objects_per_fetch: page_max_objs,
            max_bytes_per_fetch: page_max_bytes,
            max_requests_per_minute: 100,
        };
        let mut serving = SnapshotServing::new(owner_limits, platform);
        let mut budget = ReceiveBudget::new(recv_max_objs, recv_max_bytes);
        let mut metrics = ReceiveHeadroomMetrics::new();

        let mut cursor = 0_u64;
        let mut accepted_objects = 0_u64;
        let mut accepted_bytes = 0_u64;
        let mut paused = false;

        for step in 0..32_u64 {
            let ctx = SnapshotReadContext {
                owner: "owner-1",
                share: "share-1",
                reader: "reader-1",
                owner_tuned_limits: None,
                now_ms: 1_000 + step,
            };
            let page = serving.serve_page(&ctx, &snapshot, cursor).unwrap();
            let served_objs = u64::try_from(page.objects.len()).unwrap();
            let served_bytes: u64 = page
                .objects
                .iter()
                .map(|o| u64::try_from(o.len()).unwrap())
                .sum();
            prop_assert_eq!(served_objs, page.fetch.objects);
            prop_assert_eq!(served_bytes, page.fetch.bytes);

            let before_objs = budget.remaining_objects();
            let before_bytes = budget.remaining_bytes();
            match budget.accept_recorded(served_objs, served_bytes, &mut metrics) {
                Ok(()) => {
                    accepted_objects += served_objs;
                    accepted_bytes += served_bytes;
                }
                Err(pause) => {
                    // Denied unit must leave the budget completely unchanged.
                    prop_assert_eq!(budget.remaining_objects(), before_objs);
                    prop_assert_eq!(budget.remaining_bytes(), before_bytes);
                    prop_assert_eq!(metrics.total_pauses(), 1);
                    prop_assert_eq!(metrics.receive_pause_count(pause), 1);
                    if served_objs > before_objs {
                        prop_assert_eq!(pause, ReceivePause::ObjectLimit);
                    } else {
                        prop_assert_eq!(pause, ReceivePause::ByteLimit);
                    }
                    paused = true;
                    break;
                }
            }

            if let Some(next) = page.fetch.resume_from {
                cursor = next;
            } else {
                break;
            }
        }

        prop_assert_eq!(accepted_objects + budget.remaining_objects(), recv_max_objs);
        prop_assert_eq!(accepted_bytes + budget.remaining_bytes(), recv_max_bytes);
        if !paused {
            prop_assert_eq!(accepted_objects, u64::try_from(snapshot.len()).unwrap());
        }
    }

    #[test]
    fn prop_snapshot_serving_concurrency_cap_and_out_of_range_resume(
        cap in 1_u32..5,
        extra_offset in 0_u64..10,
    ) {
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 100,
            max_bytes_per_window: 100_000,
            window_ms: 60_000,
            max_concurrent_fetches: cap,
        };
        let mut serving = SnapshotServing::new(owner_limits, ShareServingLimits::v1_defaults());

        for _ in 0..cap {
            prop_assert!(serving.begin_owner_fetch("owner-a").is_ok());
        }
        prop_assert_eq!(
            serving.begin_owner_fetch("owner-a"),
            Err(ServingRefusal::OwnerConcurrencyExceeded)
        );
        for _ in 0..cap {
            serving.end_owner_fetch("owner-a");
        }

        let snapshot = vec![vec![1_u8; 8], vec![2_u8; 8]];
        let ctx = SnapshotReadContext {
            owner: "owner-a",
            share: "share-a",
            reader: "reader-a",
            owner_tuned_limits: None,
            now_ms: 5_000,
        };
        let past_end = u64::try_from(snapshot.len()).unwrap() + extra_offset;
        let page = serving.serve_page(&ctx, &snapshot, past_end).unwrap();
        prop_assert!(page.objects.is_empty());
        prop_assert_eq!(page.fetch.objects, 0);
        prop_assert!(page.fetch.resume_from.is_none());
    }
}

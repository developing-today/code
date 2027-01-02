#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

//! Property-based tests for [`id_sync::snapshot_serving`].

use id_sync::serving_limits::{OwnerAggregateLimits, ServingRefusal, ShareServingLimits};
use id_sync::snapshot_serving::{SnapshotReadContext, SnapshotServing};
use proptest::prelude::*;

fn generous_owner() -> OwnerAggregateLimits {
    OwnerAggregateLimits {
        max_objects_per_window: u64::MAX,
        max_bytes_per_window: u64::MAX,
        window_ms: 60_000,
        max_concurrent_fetches: 16,
    }
}

proptest! {
    #[test]
    fn effective_limits_clamps_owner_tuning_to_platform_ceilings(
        p_obj in 1u64..=10_000,
        p_bytes in 1u64..=1_000_000,
        p_rpm in 1u32..=1_000,
        o_obj in 1u64..=10_000,
        o_bytes in 1u64..=1_000_000,
        o_rpm in 1u32..=1_000,
    ) {
        let ceilings = ShareServingLimits {
            max_objects_per_fetch: p_obj,
            max_bytes_per_fetch: p_bytes,
            max_requests_per_minute: p_rpm,
        };
        let tuned = ShareServingLimits {
            max_objects_per_fetch: o_obj,
            max_bytes_per_fetch: o_bytes,
            max_requests_per_minute: o_rpm,
        };
        let serving = SnapshotServing::new(generous_owner(), ceilings);
        prop_assert_eq!(*serving.platform_ceilings(), ceilings);

        let ctx_none = SnapshotReadContext {
            owner: "o",
            share: "s",
            reader: "r",
            owner_tuned_limits: None,
            now_ms: 0,
        };
        // Untuned shares fall back to the v1 defaults, still clamped
        // field-by-field to the platform ceilings (serving_limits.rs
        // `ShareServingLimits::effective`), not to the ceilings alone.
        let defaults = ShareServingLimits::v1_defaults();
        prop_assert_eq!(
            serving.effective_limits(&ctx_none),
            ShareServingLimits {
                max_objects_per_fetch: defaults
                    .max_objects_per_fetch
                    .min(ceilings.max_objects_per_fetch),
                max_bytes_per_fetch: defaults
                    .max_bytes_per_fetch
                    .min(ceilings.max_bytes_per_fetch),
                max_requests_per_minute: defaults
                    .max_requests_per_minute
                    .min(ceilings.max_requests_per_minute),
            }
        );

        let ctx_some = SnapshotReadContext {
            owner: "o",
            share: "s",
            reader: "r",
            owner_tuned_limits: Some(&tuned),
            now_ms: 0,
        };
        let eff = serving.effective_limits(&ctx_some);
        prop_assert_eq!(eff.max_objects_per_fetch, p_obj.min(o_obj));
        prop_assert_eq!(eff.max_bytes_per_fetch, p_bytes.min(o_bytes));
        prop_assert_eq!(eff.max_requests_per_minute, p_rpm.min(o_rpm));
    }

    #[test]
    fn resume_paging_partitions_arbitrary_snapshots_under_clamped_limits(
        sizes in prop::collection::vec(0usize..=256, 0..=48),
        p_obj in 1u64..=12,
        p_bytes in 1u64..=1_024,
        o_obj in 1u64..=12,
        o_bytes in 1u64..=1_024,
    ) {
        let ceilings = ShareServingLimits {
            max_objects_per_fetch: p_obj,
            max_bytes_per_fetch: p_bytes,
            max_requests_per_minute: u32::MAX,
        };
        let tuned = ShareServingLimits {
            max_objects_per_fetch: o_obj,
            max_bytes_per_fetch: o_bytes,
            max_requests_per_minute: u32::MAX,
        };
        let mut serving = SnapshotServing::new(generous_owner(), ceilings);
        let snap: Vec<Vec<u8>> = sizes
            .iter()
            .enumerate()
            .map(|(i, &len)| vec![u8::try_from(i % 251).expect("byte pattern fits u8"); len])
            .collect();
        let ctx = SnapshotReadContext {
            owner: "owner",
            share: "share",
            reader: "reader",
            owner_tuned_limits: Some(&tuned),
            now_ms: 0,
        };
        let eff = serving.effective_limits(&ctx);

        let mut collected = Vec::new();
        let mut from = 0u64;
        loop {
            let page = serving.serve_page(&ctx, &snap, from).expect("page serves");
            prop_assert_eq!(page.fetch.start, from);
            prop_assert_eq!(
                u64::try_from(page.len()).expect("page len fits u64"),
                page.fetch.objects
            );
            prop_assert_eq!(page.is_empty(), page.len() == 0);
            prop_assert_eq!(page.is_complete(), !page.is_capped());
            prop_assert_eq!(page.is_capped(), page.resume_from().is_some());
            prop_assert!(
                u64::try_from(page.len()).expect("page len fits u64")
                    <= eff.max_objects_per_fetch.max(1)
            );

            collected.extend(page.objects.iter().cloned());
            match page.resume_from() {
                Some(next) => {
                    prop_assert!(next > from);
                    prop_assert_eq!(next, from + page.fetch.objects);
                    from = next;
                }
                None => break,
            }
        }
        prop_assert_eq!(collected, snap);
    }

    #[test]
    fn exhausted_from_offset_returns_complete_empty_page(
        sizes in prop::collection::vec(0usize..=64, 0..=16),
        extra in 0u64..=10_000,
    ) {
        let mut serving = SnapshotServing::new(generous_owner(), ShareServingLimits::v1_defaults());
        let snap: Vec<Vec<u8>> = sizes.iter().map(|&n| vec![0x42; n]).collect();
        let from = u64::try_from(snap.len())
            .expect("snapshot len fits u64")
            .saturating_add(extra);
        let ctx = SnapshotReadContext {
            owner: "owner",
            share: "share",
            reader: "reader",
            owner_tuned_limits: None,
            now_ms: 0,
        };
        let page = serving.serve_page(&ctx, &snap, from).expect("exhausted offset succeeds");
        prop_assert!(page.is_empty());
        prop_assert!(page.is_complete());
        prop_assert!(!page.is_capped());
        prop_assert_eq!(page.resume_from(), None);
        prop_assert_eq!(page.fetch.start, from);
    }

    #[test]
    fn concurrency_ceiling_refuses_while_held_and_recovers_on_end(
        max_concurrent in 1u32..=8,
    ) {
        let owner_lim = OwnerAggregateLimits {
            max_objects_per_window: u64::MAX,
            max_bytes_per_window: u64::MAX,
            window_ms: 60_000,
            max_concurrent_fetches: max_concurrent,
        };
        let mut serving = SnapshotServing::new(owner_lim, ShareServingLimits::v1_defaults());
        let snap = vec![vec![1u8; 8]];
        let ctx = SnapshotReadContext {
            owner: "owner",
            share: "share",
            reader: "reader",
            owner_tuned_limits: None,
            now_ms: 0,
        };

        for _ in 0..max_concurrent {
            prop_assert_eq!(serving.begin_owner_fetch("owner"), Ok(()));
        }
        prop_assert_eq!(
            serving.serve_page(&ctx, &snap, 0),
            Err(ServingRefusal::OwnerConcurrencyExceeded)
        );

        serving.end_owner_fetch("owner");
        prop_assert!(serving.serve_page(&ctx, &snap, 0).is_ok());

        for _ in 0..=max_concurrent {
            serving.end_owner_fetch("owner");
        }
        // Extra end_owner_fetch calls are safe no-ops.
        serving.end_owner_fetch("owner");
        prop_assert!(serving.serve_page(&ctx, &snap, 0).is_ok());
    }

    #[test]
    fn rate_limit_refuses_after_budget_and_recovers_after_window_prune(
        rpm in 1u32..=10,
    ) {
        let ceilings = ShareServingLimits {
            max_objects_per_fetch: 10,
            max_bytes_per_fetch: 1_024,
            max_requests_per_minute: rpm,
        };
        let mut serving = SnapshotServing::new(generous_owner(), ceilings);
        let snap = vec![vec![0xab; 16]];
        let mut ctx = SnapshotReadContext {
            owner: "owner",
            share: "share",
            reader: "reader",
            owner_tuned_limits: None,
            now_ms: 0,
        };

        for _ in 0..rpm {
            prop_assert!(serving.serve_page(&ctx, &snap, 0).is_ok());
        }
        let err = serving
            .serve_page(&ctx, &snap, 0)
            .expect_err("request beyond rpm must be rate limited");
        prop_assert_eq!(err.name(), "rate_limited");

        ctx.now_ms = 60_001;
        serving.prune(ctx.now_ms);
        prop_assert!(serving.serve_page(&ctx, &snap, 0).is_ok());
    }
}

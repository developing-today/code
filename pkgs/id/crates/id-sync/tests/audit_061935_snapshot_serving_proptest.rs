//! Property-based tests for `id_sync::snapshot_serving` (Crate Audit 1A).
//!
//! Covers effective-limit clamping, multi-page pagination round-trips,
//! boundary/exhausted `from` offsets, concurrency slot accounting, and
//! rate-limit window pruning. Refs #5800, #5802.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::serving_limits::{
    OwnerAggregateLimits, RATE_WINDOW_MS, ServingRefusal, ShareServingLimits,
};
use id_sync::snapshot_serving::{SnapshotReadContext, SnapshotServing};
use proptest::prelude::*;

fn limits_strategy() -> impl Strategy<Value = ShareServingLimits> {
    (1u64..=32, 1u64..=4096, 1u32..=64).prop_map(
        |(max_objects_per_fetch, max_bytes_per_fetch, max_requests_per_minute)| {
            ShareServingLimits {
                max_objects_per_fetch,
                max_bytes_per_fetch,
                max_requests_per_minute,
            }
        },
    )
}

fn generous_owner_limits() -> OwnerAggregateLimits {
    OwnerAggregateLimits {
        max_objects_per_window: 100_000,
        max_bytes_per_window: 100_000_000,
        window_ms: 60_000,
        max_concurrent_fetches: 4,
    }
}

proptest! {
    #[test]
    fn effective_limits_never_exceed_platform_ceilings(
        ceiling in limits_strategy(),
        tuned in prop::option::of(limits_strategy()),
        now_ms in any::<u64>(),
    ) {
        let serving = SnapshotServing::new(generous_owner_limits(), ceiling.clone());
        let ctx = SnapshotReadContext {
            owner: "owner-a",
            share: "share-1",
            reader: "reader-1",
            owner_tuned_limits: tuned.as_ref(),
            now_ms,
        };
        let eff = serving.effective_limits(&ctx);
        prop_assert_eq!(serving.platform_ceilings(), &ceiling);
        prop_assert!(eff.max_objects_per_fetch <= ceiling.max_objects_per_fetch);
        prop_assert!(eff.max_bytes_per_fetch <= ceiling.max_bytes_per_fetch);
        prop_assert!(eff.max_requests_per_minute <= ceiling.max_requests_per_minute);
        if let Some(ref t) = tuned {
            prop_assert!(eff.max_objects_per_fetch <= t.max_objects_per_fetch);
            prop_assert!(eff.max_bytes_per_fetch <= t.max_bytes_per_fetch);
            prop_assert!(eff.max_requests_per_minute <= t.max_requests_per_minute);
        }
    }

    #[test]
    fn pagination_reconstructs_full_snapshot_losslessly(
        sizes in prop::collection::vec(0usize..=128, 0..=40),
        max_objects in 1u64..=8,
        max_bytes in 128u64..=512,
    ) {
        let snapshot: Vec<Vec<u8>> = sizes
            .iter()
            .enumerate()
            .map(|(i, &sz)| vec![u8::try_from(i % 251).unwrap_or(0); sz])
            .collect();
        let ceiling = ShareServingLimits {
            max_objects_per_fetch: max_objects,
            max_bytes_per_fetch: max_bytes,
            max_requests_per_minute: 1000,
        };
        let mut serving = SnapshotServing::new(generous_owner_limits(), ceiling);
        let ctx = SnapshotReadContext {
            owner: "owner-p",
            share: "share-p",
            reader: "reader-p",
            owner_tuned_limits: None,
            now_ms: 1_000,
        };

        let mut collected: Vec<Vec<u8>> = Vec::new();
        let mut from = 0u64;
        let mut steps = 0usize;
        loop {
            steps += 1;
            prop_assert!(steps <= snapshot.len() + 2);
            let page = serving.serve_page(&ctx, &snapshot, from).unwrap();
            prop_assert_eq!(page.len(), page.objects.len());
            prop_assert_eq!(page.is_empty(), page.objects.is_empty());
            collected.extend(page.objects.iter().cloned());
            if let Some(next) = page.resume_from() {
                prop_assert!(page.is_capped());
                prop_assert!(!page.is_complete());
                prop_assert!(next > from);
                from = next;
            } else {
                prop_assert!(page.is_complete());
                prop_assert!(!page.is_capped());
                break;
            }
        }
        prop_assert_eq!(collected, snapshot);
    }

    #[test]
    fn exhausted_or_extreme_from_returns_empty_complete_page(
        count in 0usize..=16,
        extra in prop::sample::select(vec![0u64, 1, 100, u64::MAX]),
    ) {
        let snapshot: Vec<Vec<u8>> = (0..count).map(|i| vec![u8::try_from(i).unwrap_or(0); 8]).collect();
        let mut serving = SnapshotServing::new(
            generous_owner_limits(),
            ShareServingLimits::v1_defaults(),
        );
        let ctx = SnapshotReadContext {
            owner: "owner-e",
            share: "share-e",
            reader: "reader-e",
            owner_tuned_limits: None,
            now_ms: 5_000,
        };
        let from = (count as u64).saturating_add(extra);
        let page = serving.serve_page(&ctx, &snapshot, from).unwrap();
        prop_assert!(page.is_empty());
        prop_assert_eq!(page.len(), 0);
        prop_assert!(page.is_complete());
        prop_assert!(!page.is_capped());
        prop_assert_eq!(page.resume_from(), None);
    }

    #[test]
    fn concurrency_slots_and_rate_window_prune_enforce_bounds(
        max_concurrent in 1u32..=4,
        max_rpm in 1u32..=5,
        start_ms in 1_000u64..=1_000_000,
    ) {
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 10_000,
            max_bytes_per_window: 10_000_000,
            window_ms: 60_000,
            max_concurrent_fetches: max_concurrent,
        };
        let ceiling = ShareServingLimits {
            max_objects_per_fetch: 10,
            max_bytes_per_fetch: 4096,
            max_requests_per_minute: max_rpm,
        };
        let mut serving = SnapshotServing::new(owner_limits, ceiling);
        let snapshot = vec![vec![1u8; 4]];

        for _ in 0..max_concurrent {
            prop_assert!(serving.begin_owner_fetch("owner-c").is_ok());
        }
        let ctx = SnapshotReadContext {
            owner: "owner-c",
            share: "share-c",
            reader: "reader-c",
            owner_tuned_limits: None,
            now_ms: start_ms,
        };
        prop_assert_eq!(
            serving.serve_page(&ctx, &snapshot, 0).unwrap_err(),
            ServingRefusal::OwnerConcurrencyExceeded
        );
        for _ in 0..=max_concurrent {
            serving.end_owner_fetch("owner-c");
        }

        for _ in 0..max_rpm {
            prop_assert!(serving.serve_page(&ctx, &snapshot, 0).is_ok());
        }
        let err = serving.serve_page(&ctx, &snapshot, 0).unwrap_err();
        prop_assert!(err.is_rate_limited());

        let later_ms = start_ms.saturating_add(RATE_WINDOW_MS).saturating_add(1);
        serving.prune(later_ms);
        let later_ctx = SnapshotReadContext {
            now_ms: later_ms,
            ..ctx
        };
        prop_assert!(serving.serve_page(&later_ctx, &snapshot, 0).is_ok());
    }
}

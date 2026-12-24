#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_sync::serving_limits::{
    OwnerAggregateLimits, RATE_WINDOW_MS, ServingRefusal, ShareServingLimits,
};
use id_sync::snapshot_serving::{SnapshotReadContext, SnapshotServing};
use proptest::prelude::*;

fn make_snapshot(sizes: &[usize]) -> Vec<Vec<u8>> {
    sizes
        .iter()
        .enumerate()
        .map(|(idx, &len)| vec![u8::try_from(idx % 251).unwrap(); len])
        .collect()
}

fn generous_owner(concurrent: u32) -> OwnerAggregateLimits {
    OwnerAggregateLimits {
        max_objects_per_window: u64::MAX,
        max_bytes_per_window: u64::MAX,
        window_ms: RATE_WINDOW_MS,
        max_concurrent_fetches: concurrent,
    }
}

fn unbounded_ceilings() -> ShareServingLimits {
    ShareServingLimits {
        max_objects_per_fetch: u64::MAX,
        max_bytes_per_fetch: u64::MAX,
        max_requests_per_minute: u32::MAX,
    }
}

proptest! {
    #[test]
    fn paging_resume_exact_partition_and_cap_invariants(
        sizes in prop::collection::vec(0usize..400, 0..40),
        max_objects in 1u64..=16,
        max_bytes in 1u64..=1_200,
    ) {
        let snap = make_snapshot(&sizes);
        let tuned = ShareServingLimits {
            max_objects_per_fetch: max_objects,
            max_bytes_per_fetch: max_bytes,
            max_requests_per_minute: u32::MAX,
        };
        let mut serving = SnapshotServing::new(generous_owner(8), unbounded_ceilings());
        let ctx = SnapshotReadContext {
            owner: "owner-a",
            share: "share-a",
            reader: "reader-a",
            owner_tuned_limits: Some(&tuned),
            now_ms: 1_000,
        };

        let mut collected = Vec::new();
        let mut from = 0u64;
        loop {
            let page = serving.serve_page(&ctx, &snap, from).unwrap();
            prop_assert_eq!(page.fetch.start, from);
            prop_assert_eq!(u64::try_from(page.objects.len()).unwrap(), page.fetch.objects);
            prop_assert!(page.fetch.objects <= max_objects);
            if page.objects.len() > 1 {
                prop_assert!(page.fetch.bytes <= max_bytes);
            }
            let actual_bytes: u64 = page
                .objects
                .iter()
                .map(|obj| u64::try_from(obj.len()).unwrap())
                .sum();
            prop_assert_eq!(page.fetch.bytes, actual_bytes);
            prop_assert_eq!(page.fetch.capped_by.is_some(), page.fetch.resume_from.is_some());

            collected.extend(page.objects.iter().cloned());
            match page.fetch.resume_from {
                Some(next) => {
                    prop_assert!(page.fetch.objects > 0);
                    prop_assert_eq!(next, from + page.fetch.objects);
                    from = next;
                }
                None => break,
            }
        }
        prop_assert_eq!(collected, snap);
    }

    #[test]
    fn owner_tuning_never_exceeds_platform_ceilings(
        sizes in prop::collection::vec(1usize..120, 1..24),
        owner_objs in 1u64..=32,
        owner_bytes in 1u64..=2_000,
        ceil_objs in 1u64..=16,
        ceil_bytes in 1u64..=1_000,
    ) {
        let snap = make_snapshot(&sizes);
        let owner_tuned = ShareServingLimits {
            max_objects_per_fetch: owner_objs,
            max_bytes_per_fetch: owner_bytes,
            max_requests_per_minute: 1_000,
        };
        let ceilings = ShareServingLimits {
            max_objects_per_fetch: ceil_objs,
            max_bytes_per_fetch: ceil_bytes,
            max_requests_per_minute: 1_000,
        };
        let mut serving = SnapshotServing::new(generous_owner(4), ceilings);
        let ctx = SnapshotReadContext {
            owner: "owner-b",
            share: "share-b",
            reader: "reader-b",
            owner_tuned_limits: Some(&owner_tuned),
            now_ms: 500,
        };

        let page = serving.serve_page(&ctx, &snap, 0).unwrap();
        let eff_objs = owner_objs.min(ceil_objs);
        let eff_bytes = owner_bytes.min(ceil_bytes);
        prop_assert!(page.fetch.objects <= eff_objs);
        if page.objects.len() > 1 {
            prop_assert!(page.fetch.bytes <= eff_bytes);
        }
    }

    #[test]
    fn out_of_range_from_always_returns_complete_empty_page(
        sizes in prop::collection::vec(0usize..64, 0..16),
        extra in 0u64..=1_000,
    ) {
        let snap = make_snapshot(&sizes);
        let from = u64::try_from(snap.len()).unwrap().saturating_add(extra);
        let mut serving = SnapshotServing::new(generous_owner(4), unbounded_ceilings());
        let ctx = SnapshotReadContext {
            owner: "owner-c",
            share: "share-c",
            reader: "reader-c",
            owner_tuned_limits: None,
            now_ms: 0,
        };

        let page = serving.serve_page(&ctx, &snap, from).unwrap();
        prop_assert!(page.objects.is_empty());
        prop_assert_eq!(page.fetch.start, from);
        prop_assert_eq!(page.fetch.objects, 0);
        prop_assert_eq!(page.fetch.bytes, 0);
        prop_assert_eq!(page.fetch.capped_by, None);
        prop_assert_eq!(page.fetch.resume_from, None);
    }

    #[test]
    fn rate_limit_refusal_and_window_reset(
        max_rpm in 1u32..=8,
        base_ms in 0u64..1_000_000,
    ) {
        let snap = make_snapshot(&[16, 16]);
        let limits = ShareServingLimits {
            max_objects_per_fetch: 10,
            max_bytes_per_fetch: 1_000,
            max_requests_per_minute: max_rpm,
        };
        let mut serving = SnapshotServing::new(generous_owner(4), limits);
        let ctx = SnapshotReadContext {
            owner: "owner-d",
            share: "share-d",
            reader: "reader-d",
            owner_tuned_limits: Some(&limits),
            now_ms: base_ms,
        };

        for _ in 0..max_rpm {
            prop_assert!(serving.serve_page(&ctx, &snap, 0).is_ok());
        }
        let err = serving.serve_page(&ctx, &snap, 0).unwrap_err();
        prop_assert!(matches!(
            err,
            ServingRefusal::RateLimited { retry_after_ms } if retry_after_ms > 0
        ), "expected RateLimited");

        let next_window = base_ms.saturating_add(RATE_WINDOW_MS);
        serving.prune(next_window);
        let ctx_after = SnapshotReadContext {
            now_ms: next_window,
            ..ctx
        };
        prop_assert!(serving.serve_page(&ctx_after, &snap, 0).is_ok());
    }

    #[test]
    fn owner_aggregate_refusal_is_all_or_nothing(
        first_count in 1u64..=5,
        obj_len in 1usize..=64,
    ) {
        let snap = make_snapshot(&vec![obj_len; usize::try_from(first_count + 2).unwrap()]);
        // Budget allows `first_count + 1` objects total.
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: first_count + 1,
            max_bytes_per_window: u64::MAX,
            window_ms: RATE_WINDOW_MS,
            max_concurrent_fetches: 4,
        };
        let share_limits = ShareServingLimits {
            max_objects_per_fetch: first_count + 1,
            max_bytes_per_fetch: u64::MAX,
            max_requests_per_minute: 100,
        };
        let mut serving = SnapshotServing::new(owner_limits, share_limits);
        let ctx_first = SnapshotReadContext {
            owner: "owner-e",
            share: "share-e",
            reader: "reader-e",
            owner_tuned_limits: Some(&ShareServingLimits {
                max_objects_per_fetch: first_count,
                max_bytes_per_fetch: u64::MAX,
                max_requests_per_minute: 100,
            }),
            now_ms: 100,
        };
        // Charge `first_count` objects; 1 object of budget remains.
        let p1 = serving.serve_page(&ctx_first, &snap, 0).unwrap();
        prop_assert_eq!(p1.fetch.objects, first_count);

        // Requesting 2 remaining objects exceeds budget and must fail without consuming the last 1.
        let ctx_two = SnapshotReadContext {
            owner_tuned_limits: Some(&share_limits),
            ..ctx_first
        };
        let err = serving.serve_page(&ctx_two, &snap, first_count).unwrap_err();
        prop_assert_eq!(err, ServingRefusal::OwnerAggregateExceeded);

        // Requesting 1 object still fits in the unconsumed budget.
        let last = serving
            .serve_page(&ctx_two, &snap, first_count + 1)
            .unwrap();
        prop_assert_eq!(last.fetch.objects, 1);
    }

    #[test]
    fn owner_concurrency_slots_balance_and_end_is_safe(
        max_concurrent in 1u32..=8,
        extra_ends in 0u32..=4,
    ) {
        let snap = make_snapshot(&[8]);
        let mut serving = SnapshotServing::new(generous_owner(max_concurrent), unbounded_ceilings());
        let ctx = SnapshotReadContext {
            owner: "owner-f",
            share: "share-f",
            reader: "reader-f",
            owner_tuned_limits: None,
            now_ms: 0,
        };

        for _ in 0..max_concurrent {
            prop_assert!(serving.begin_owner_fetch("owner-f").is_ok());
        }
        let err = serving.serve_page(&ctx, &snap, 0).unwrap_err();
        prop_assert_eq!(err, ServingRefusal::OwnerConcurrencyExceeded);

        // Releasing one slot admits serve_page, which releases its own slot before returning.
        serving.end_owner_fetch("owner-f");
        prop_assert!(serving.serve_page(&ctx, &snap, 0).is_ok());
        prop_assert!(serving.serve_page(&ctx, &snap, 0).is_ok());

        for _ in 0..(max_concurrent + extra_ends) {
            serving.end_owner_fetch("owner-f");
        }
        prop_assert!(serving.begin_owner_fetch("owner-f").is_ok());
    }
}

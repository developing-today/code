//! Property-based audit tests for `id_sync::snapshot_serving` covering
//! full O(N) snapshot pagination through `SnapshotServing::serve_page`,
//! exact object/byte reassembly across `resume_from` cursors,
//! `effective_limits` clamping against `platform_ceilings`, concurrency
//! slot acquisition/release, and out-of-range resume behavior
//! (Refs #4406, Refs #25105).

use id_sync::serving_limits::{OwnerAggregateLimits, ServingRefusal, ShareServingLimits};
use id_sync::snapshot_serving::{SnapshotReadContext, SnapshotServing};
use proptest::prelude::*;

fn arb_share_limits() -> impl Strategy<Value = ShareServingLimits> {
    (1u64..=12, 1u64..=256, 1u32..=64).prop_map(
        |(max_objects_per_fetch, max_bytes_per_fetch, max_requests_per_minute)| {
            ShareServingLimits {
                max_objects_per_fetch,
                max_bytes_per_fetch,
                max_requests_per_minute,
            }
        },
    )
}

proptest! {
    #[test]
    fn serve_page_reconstructs_entire_snapshot_in_exact_order_without_loss(
        snapshot in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..96), 0..32),
        max_obj in 1u64..=8,
        max_bytes in 1u64..=128,
        now_ms in 0u64..100_000,
    ) {
        let ceilings = ShareServingLimits {
            max_objects_per_fetch: max_obj,
            max_bytes_per_fetch: max_bytes,
            max_requests_per_minute: 100,
        };
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 10_000,
            max_bytes_per_window: 10_000_000,
            window_ms: 60_000,
            max_concurrent_fetches: 4,
        };
        let mut serving = SnapshotServing::new(owner_limits, ceilings);
        prop_assert_eq!(serving.platform_ceilings(), &ceilings);

        let ctx = SnapshotReadContext {
            owner: "owner-a",
            share: "share-a",
            reader: "reader-a",
            owner_tuned_limits: None,
            now_ms,
        };

        let mut cursor: u64 = 0;
        let mut collected: Vec<Vec<u8>> = Vec::new();
        let mut pages = 0usize;
        let max_pages = snapshot.len().saturating_add(2);

        loop {
            pages += 1;
            prop_assert!(pages <= max_pages);

            let page = match serving.serve_page(&ctx, &snapshot, cursor) {
                Ok(p) => p,
                Err(err) => return Err(TestCaseError::fail(format!("serve_page failed: {err:?}"))),
            };
            prop_assert_eq!(page.fetch.start, cursor);
            prop_assert_eq!(page.len(), page.objects.len());
            prop_assert_eq!(page.is_empty(), page.objects.is_empty());
            prop_assert_eq!(page.is_capped(), page.resume_from().is_some());
            prop_assert_eq!(page.is_complete(), !page.is_capped());

            for obj in page.objects {
                collected.push(obj.clone());
            }

            match page.resume_from() {
                Some(next) => {
                    prop_assert!(next > cursor);
                    cursor = next;
                }
                None => break,
            }
        }

        prop_assert_eq!(collected, snapshot);
    }

    #[test]
    fn effective_limits_clamps_owner_tuning_to_platform_ceilings(
        ceilings in arb_share_limits(),
        tuned in arb_share_limits(),
    ) {
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 1000,
            max_bytes_per_window: 1_000_000,
            window_ms: 60_000,
            max_concurrent_fetches: 2,
        };
        let serving = SnapshotServing::new(owner_limits, ceilings);

        let ctx_none = SnapshotReadContext {
            owner: "o",
            share: "s",
            reader: "r",
            owner_tuned_limits: None,
            now_ms: 0,
        };
        let defaults = ShareServingLimits::v1_defaults();
        let expected_none = ShareServingLimits {
            max_objects_per_fetch: defaults
                .max_objects_per_fetch
                .min(ceilings.max_objects_per_fetch),
            max_bytes_per_fetch: defaults
                .max_bytes_per_fetch
                .min(ceilings.max_bytes_per_fetch),
            max_requests_per_minute: defaults
                .max_requests_per_minute
                .min(ceilings.max_requests_per_minute),
        };
        prop_assert_eq!(serving.effective_limits(&ctx_none), expected_none);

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

    #[test]
    fn serve_page_releases_concurrency_slot_on_refusal_and_respects_external_holds(
        max_conc in 1u32..=6,
        now_ms in 0u64..100_000,
    ) {
        let ceilings = ShareServingLimits {
            max_objects_per_fetch: 10,
            max_bytes_per_fetch: 1024,
            max_requests_per_minute: 20,
        };
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 10,
            max_bytes_per_window: 10, // intentionally small to trigger OwnerAggregateExceeded
            window_ms: 60_000,
            max_concurrent_fetches: max_conc,
        };
        let mut serving = SnapshotServing::new(owner_limits, ceilings);
        let big_snapshot = vec![vec![7u8; 64]];
        let ctx = SnapshotReadContext {
            owner: "owner-c",
            share: "share-c",
            reader: "reader-c",
            owner_tuned_limits: None,
            now_ms,
        };

        // Refused serve_page must release its concurrency slot cleanly.
        let refused = serving.serve_page(&ctx, &big_snapshot, 0);
        prop_assert_eq!(refused, Err(ServingRefusal::OwnerAggregateExceeded));

        // All `max_conc` external slots must still be available.
        for _ in 0..max_conc {
            prop_assert_eq!(serving.begin_owner_fetch("owner-c"), Ok(()));
        }
        // Now serve_page must fail with OwnerConcurrencyExceeded.
        prop_assert_eq!(
            serving.serve_page(&ctx, &big_snapshot, 0),
            Err(ServingRefusal::OwnerConcurrencyExceeded)
        );
        // Releasing one slot allows serve_page to proceed past concurrency check.
        serving.end_owner_fetch("owner-c");
        prop_assert_eq!(
            serving.serve_page(&ctx, &big_snapshot, 0),
            Err(ServingRefusal::OwnerAggregateExceeded)
        );
    }

    #[test]
    fn past_end_resume_returns_complete_empty_page(
        snapshot in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..16), 0..10),
        extra_offset in 0u64..100,
    ) {
        let ceilings = ShareServingLimits::v1_defaults();
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 1000,
            max_bytes_per_window: 1_000_000,
            window_ms: 60_000,
            max_concurrent_fetches: 4,
        };
        let mut serving = SnapshotServing::new(owner_limits, ceilings);
        let ctx = SnapshotReadContext {
            owner: "owner-e",
            share: "share-e",
            reader: "reader-e",
            owner_tuned_limits: None,
            now_ms: 1000,
        };
        let from = u64::try_from(snapshot.len())
            .unwrap_or(u64::MAX)
            .saturating_add(extra_offset);
        let page = match serving.serve_page(&ctx, &snapshot, from) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("serve_page failed: {err:?}"))),
        };
        prop_assert!(page.is_empty());
        prop_assert!(page.is_complete());
        prop_assert_eq!(page.resume_from(), None);
        prop_assert_eq!(page.fetch.start, from);
    }
}

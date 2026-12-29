//! Property-based tests for `id_sync::snapshot_serving`:
//! exact full-snapshot reconstruction across paged chunk-resume fetches,
//! object/byte cap enforcement, rate-limit and concurrency refusals, and
//! exhausted-offset termination.

use id_sync::serving_limits::{FetchCap, OwnerAggregateLimits, ServingRefusal, ShareServingLimits};
use id_sync::snapshot_serving::{SnapshotReadContext, SnapshotServing};
use proptest::prelude::*;

fn permissive_owner_limits() -> OwnerAggregateLimits {
    OwnerAggregateLimits {
        max_objects_per_window: 100_000,
        max_bytes_per_window: 100_000_000,
        window_ms: 60_000,
        max_concurrent_fetches: 4,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn paged_resume_reconstructs_exact_snapshot_without_duplication_or_loss(
        snapshot in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..32), 0..40),
        max_objects in 1u64..8,
        max_bytes in 32u64..256,
    ) {
        let ceilings = ShareServingLimits {
            max_objects_per_fetch: max_objects,
            max_bytes_per_fetch: max_bytes,
            max_requests_per_minute: 1_000,
        };
        let mut serving = SnapshotServing::new(permissive_owner_limits(), ceilings);
        let mut collected: Vec<Vec<u8>> = Vec::new();
        let mut cursor = 0u64;
        let mut steps = 0usize;

        loop {
            steps += 1;
            prop_assert!(steps <= snapshot.len() + 2, "paging did not terminate");

            let ctx = SnapshotReadContext {
                owner: "owner-1",
                share: "share-1",
                reader: "reader-1",
                owner_tuned_limits: None,
                now_ms: 1_000,
            };
            let page = match serving.serve_page(&ctx, &snapshot, cursor) {
                Ok(p) => p,
                Err(err) => return Err(TestCaseError::fail(format!("serve_page refused: {err:?}"))),
            };
            prop_assert_eq!(page.fetch.start, cursor);
            prop_assert_eq!(page.len(), usize::try_from(page.fetch.objects).unwrap_or(usize::MAX));
            prop_assert_eq!(page.is_empty(), page.objects.is_empty());
            prop_assert_eq!(page.is_capped(), page.resume_from().is_some());
            prop_assert_eq!(page.is_complete(), !page.is_capped());

            for obj in page.objects {
                collected.push(obj.clone());
            }

            if let Some(next) = page.resume_from() {
                prop_assert!(next > cursor, "resume cursor must strictly advance");
                cursor = next;
            } else {
                break;
            }
        }

        prop_assert_eq!(collected, snapshot);
    }

    #[test]
    fn owner_tuned_limits_clamp_down_but_never_exceed_platform_ceilings(
        snapshot in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..16), 5..25),
        platform_objs in 2u64..6,
        tuned_objs in 1u64..12,
    ) {
        let ceilings = ShareServingLimits {
            max_objects_per_fetch: platform_objs,
            max_bytes_per_fetch: 100_000,
            max_requests_per_minute: 1_000,
        };
        let tuned = ShareServingLimits {
            max_objects_per_fetch: tuned_objs,
            max_bytes_per_fetch: 100_000,
            max_requests_per_minute: 1_000,
        };
        let mut serving = SnapshotServing::new(permissive_owner_limits(), ceilings);
        let ctx = SnapshotReadContext {
            owner: "owner-clamp",
            share: "share-clamp",
            reader: "reader-clamp",
            owner_tuned_limits: Some(&tuned),
            now_ms: 5_000,
        };

        let page = match serving.serve_page(&ctx, &snapshot, 0) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("serve_page failed: {err:?}"))),
        };
        let effective_cap = platform_objs.min(tuned_objs);
        prop_assert!(page.fetch.objects <= effective_cap);
        if u64::try_from(snapshot.len()).unwrap_or(u64::MAX) > effective_cap {
            prop_assert_eq!(page.fetch.capped_by, Some(FetchCap::Objects));
            prop_assert_eq!(page.resume_from(), Some(effective_cap));
        }
    }

    #[test]
    fn exhausted_offset_returns_empty_complete_page(
        snapshot in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..16), 0..16),
        extra in 0u64..100,
    ) {
        let mut serving =
            SnapshotServing::new(permissive_owner_limits(), ShareServingLimits::v1_defaults());
        let past_end = u64::try_from(snapshot.len())
            .unwrap_or(u64::MAX)
            .saturating_add(extra);
        let ctx = SnapshotReadContext {
            owner: "owner-eof",
            share: "share-eof",
            reader: "reader-eof",
            owner_tuned_limits: None,
            now_ms: 10_000,
        };
        let page = match serving.serve_page(&ctx, &snapshot, past_end) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("serve_page failed: {err:?}"))),
        };
        prop_assert!(page.is_empty());
        prop_assert!(page.is_complete());
        prop_assert_eq!(page.fetch.objects, 0);
        prop_assert_eq!(page.fetch.bytes, 0);
    }

    #[test]
    fn rate_limit_refuses_excess_requests_within_window(
        max_rpm in 1u32..5,
    ) {
        let ceilings = ShareServingLimits {
            max_objects_per_fetch: 10,
            max_bytes_per_fetch: 10_000,
            max_requests_per_minute: max_rpm,
        };
        let mut serving = SnapshotServing::new(permissive_owner_limits(), ceilings);
        let snapshot = vec![vec![1u8, 2, 3]];
        let ctx = SnapshotReadContext {
            owner: "owner-rate",
            share: "share-rate",
            reader: "reader-rate",
            owner_tuned_limits: None,
            now_ms: 1_000,
        };
        for _ in 0..max_rpm {
            prop_assert!(serving.serve_page(&ctx, &snapshot, 0).is_ok());
        }
        let refused = serving.serve_page(&ctx, &snapshot, 0);
        prop_assert!(matches!(refused, Err(ServingRefusal::RateLimited { .. })), "expected RateLimited refusal");
    }
}

#[test]
fn owner_concurrency_refusal_clears_after_end_owner_fetch() {
    let owner_limits = OwnerAggregateLimits {
        max_objects_per_window: 1_000,
        max_bytes_per_window: 1_000_000,
        window_ms: 60_000,
        max_concurrent_fetches: 1,
    };
    let mut serving = SnapshotServing::new(owner_limits, ShareServingLimits::v1_defaults());
    let snapshot = vec![vec![42u8; 8]];
    let ctx = SnapshotReadContext {
        owner: "owner-conc",
        share: "share-conc",
        reader: "reader-conc",
        owner_tuned_limits: None,
        now_ms: 2_000,
    };

    assert!(serving.begin_owner_fetch("owner-conc").is_ok());
    assert_eq!(
        serving.serve_page(&ctx, &snapshot, 0),
        Err(ServingRefusal::OwnerConcurrencyExceeded)
    );
    serving.end_owner_fetch("owner-conc");
    assert!(serving.serve_page(&ctx, &snapshot, 0).is_ok());
}

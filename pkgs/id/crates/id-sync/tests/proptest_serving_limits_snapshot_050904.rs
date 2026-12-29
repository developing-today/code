#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Property-based tests for `serving_limits` and `snapshot_serving`.
//! Refs #4406, #20785.

use id_sync::serving_limits::{
    LimitsError, OwnerAggregateLimits, ServingRefusal, ShareServingLimits, plan_fetch,
};
use id_sync::snapshot_serving::{SnapshotReadContext, SnapshotServing};
use proptest::prelude::*;

fn arb_share_limits() -> impl Strategy<Value = ShareServingLimits> {
    (1u64..=32, 1u64..=256, 1u32..=32).prop_map(|(objs, bytes, rpm)| ShareServingLimits {
        max_objects_per_fetch: objs,
        max_bytes_per_fetch: bytes,
        max_requests_per_minute: rpm,
    })
}

proptest! {
    #[test]
    fn effective_limits_always_clamp_to_platform_ceilings(
        owner_tuned in proptest::option::of(arb_share_limits()),
        ceilings in arb_share_limits(),
    ) {
        let eff = ShareServingLimits::effective(owner_tuned.as_ref(), &ceilings);
        prop_assert!(eff.max_objects_per_fetch <= ceilings.max_objects_per_fetch);
        prop_assert!(eff.max_bytes_per_fetch <= ceilings.max_bytes_per_fetch);
        prop_assert!(eff.max_requests_per_minute <= ceilings.max_requests_per_minute);

        let base = owner_tuned.unwrap_or_else(ShareServingLimits::v1_defaults);
        prop_assert!(eff.max_objects_per_fetch <= base.max_objects_per_fetch);
        prop_assert!(eff.max_bytes_per_fetch <= base.max_bytes_per_fetch);
        prop_assert!(eff.max_requests_per_minute <= base.max_requests_per_minute);

        // JSON roundtrip preserves exact configuration values.
        let json = serde_json::to_vec(&eff).unwrap();
        let decoded: ShareServingLimits = serde_json::from_slice(&json).unwrap();
        prop_assert_eq!(decoded, eff);
    }

    #[test]
    fn limits_validate_rejects_any_zero_field_by_name(
        objs in 0u64..=4,
        bytes in 0u64..=4,
        rpm in 0u32..=4,
        window_ms in 0u64..=4,
        conc in 0u32..=4,
    ) {
        let share = ShareServingLimits {
            max_objects_per_fetch: objs,
            max_bytes_per_fetch: bytes,
            max_requests_per_minute: rpm,
        };
        let expected_share = if objs == 0 {
            Err(LimitsError::Zero("max_objects_per_fetch"))
        } else if bytes == 0 {
            Err(LimitsError::Zero("max_bytes_per_fetch"))
        } else if rpm == 0 {
            Err(LimitsError::Zero("max_requests_per_minute"))
        } else {
            Ok(())
        };
        prop_assert_eq!(share.validate(), expected_share);

        let owner = OwnerAggregateLimits {
            max_objects_per_window: objs,
            max_bytes_per_window: bytes,
            window_ms,
            max_concurrent_fetches: conc,
        };
        let expected_owner = if objs == 0 {
            Err(LimitsError::Zero("max_objects_per_window"))
        } else if bytes == 0 {
            Err(LimitsError::Zero("max_bytes_per_window"))
        } else if window_ms == 0 {
            Err(LimitsError::Zero("window_ms"))
        } else if conc == 0 {
            Err(LimitsError::Zero("max_concurrent_fetches"))
        } else {
            Ok(())
        };
        prop_assert_eq!(owner.validate(), expected_owner);
    }

    #[test]
    fn plan_fetch_resumes_contiguously_and_conserves_all_objects_and_bytes(
        sizes in proptest::collection::vec(0u64..=128, 0..40),
        max_objects in 1u64..=8,
        max_bytes in 1u64..=96,
    ) {
        let limits = ShareServingLimits {
            max_objects_per_fetch: max_objects,
            max_bytes_per_fetch: max_bytes,
            max_requests_per_minute: 60,
        };

        let mut cursor = 0u64;
        let mut total_objects = 0u64;
        let mut total_bytes = 0u64;
        let mut steps = 0usize;

        loop {
            let page = plan_fetch(&sizes, cursor, &limits);
            prop_assert_eq!(page.start, cursor);
            prop_assert_eq!(page.capped_by.is_some(), page.resume_from.is_some());
            total_objects += page.objects;
            total_bytes += page.bytes;
            steps += 1;
            prop_assert!(steps <= sizes.len() + 1);

            if let Some(next) = page.resume_from {
                prop_assert!(page.objects >= 1);
                prop_assert_eq!(next, cursor + page.objects);
                cursor = next;
            } else {
                break;
            }
        }

        prop_assert_eq!(total_objects, sizes.len() as u64);
        prop_assert_eq!(total_bytes, sizes.iter().copied().sum::<u64>());
    }

    #[test]
    fn snapshot_serving_reconstructs_exact_snapshot_and_handles_out_of_range_resume(
        snapshot in proptest::collection::vec(proptest::collection::vec(any::<u8>(), 0..32), 0..24),
        max_objects in 1u64..=6,
        max_bytes in 1u64..=48,
        extra_past_end in 0u64..=10,
    ) {
        let ceilings = ShareServingLimits {
            max_objects_per_fetch: max_objects,
            max_bytes_per_fetch: max_bytes,
            max_requests_per_minute: 100,
        };
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 10_000,
            max_bytes_per_window: 1_000_000,
            window_ms: 60_000,
            max_concurrent_fetches: 4,
        };
        let mut serving = SnapshotServing::new(owner_limits, ceilings);
        let ctx = SnapshotReadContext {
            owner: "owner-a",
            share: "share-1",
            reader: "reader-1",
            owner_tuned_limits: None,
            now_ms: 1_000,
        };

        let mut rebuilt: Vec<Vec<u8>> = Vec::new();
        let mut cursor = 0u64;
        loop {
            let page = serving.serve_page(&ctx, &snapshot, cursor).unwrap();
            rebuilt.extend(page.objects.iter().cloned());
            if let Some(next) = page.fetch.resume_from {
                cursor = next;
            } else {
                break;
            }
        }
        prop_assert_eq!(rebuilt, snapshot.clone());

        // Out-of-range resume returns an empty completed page without panicking.
        let past = (snapshot.len() as u64) + extra_past_end;
        let tail = serving.serve_page(&ctx, &snapshot, past).unwrap();
        prop_assert!(tail.objects.is_empty());
        prop_assert!(tail.fetch.capped_by.is_none());
        prop_assert!(tail.fetch.resume_from.is_none());
    }

    #[test]
    fn aggregate_refusal_does_not_consume_reader_rate_slot(
        window_ms in 1_000u64..=10_000,
    ) {
        let ceilings = ShareServingLimits {
            max_objects_per_fetch: 10,
            max_bytes_per_fetch: 1024,
            max_requests_per_minute: 1,
        };
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 1,
            max_bytes_per_window: 1024,
            window_ms,
            max_concurrent_fetches: 2,
        };
        let mut serving = SnapshotServing::new(owner_limits, ceilings);
        let snapshot = vec![vec![1u8, 2, 3], vec![4u8, 5, 6]];

        // Two objects exceed owner aggregate limit (1 object per window).
        let ctx = SnapshotReadContext {
            owner: "owner-b",
            share: "share-b",
            reader: "reader-b",
            owner_tuned_limits: None,
            now_ms: 500,
        };
        let refused = serving.serve_page(&ctx, &snapshot, 0);
        prop_assert_eq!(refused, Err(ServingRefusal::OwnerAggregateExceeded));

        // A single-object snapshot in the same rate window must still succeed,
        // proving the aggregate refusal did not spend the reader's 1 req/min slot.
        let single = vec![vec![9u8]];
        let ok = serving.serve_page(&ctx, &single, 0);
        prop_assert!(ok.is_ok());

        // Concurrency guard enforces max_concurrent_fetches and ignores extra ends.
        serving.begin_owner_fetch("owner-b").unwrap();
        serving.begin_owner_fetch("owner-b").unwrap();
        prop_assert_eq!(
            serving.begin_owner_fetch("owner-b"),
            Err(ServingRefusal::OwnerConcurrencyExceeded)
        );
        serving.end_owner_fetch("owner-b");
        serving.end_owner_fetch("owner-b");
        serving.end_owner_fetch("owner-b"); // no-op on idle owner
        prop_assert!(serving.begin_owner_fetch("owner-b").is_ok());
    }
}

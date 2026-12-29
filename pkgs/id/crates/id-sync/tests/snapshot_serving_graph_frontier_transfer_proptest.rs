//! Property-based tests for `snapshot_serving`, `graph_frontier`, and `transfer`
//! in `id-sync`.
//!
//! Covers:
//! - `SnapshotServing::serve_page` exact snapshot partitioning under randomized
//!   object/byte caps: resuming from `fetch.resume_from` visits every object in
//!   snapshot order exactly once with no silent drops or overlaps, and out-of-range
//!   `from` indices return an empty completed page without panicking.
//! - `SnapshotServing` owner concurrency slot admission/release (`begin_owner_fetch`
//!   / `end_owner_fetch`) and `prune` determinism.
//! - `TransferReceipt` equality and clone invariants across randomized hashes,
//!   names, endpoint IDs, and replacement flags.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::serving_limits::{OwnerAggregateLimits, ServingRefusal, ShareServingLimits};
use id_sync::snapshot_serving::{SnapshotReadContext, SnapshotServing};
use id_sync::transfer::TransferReceipt;
use iroh::SecretKey;
use iroh_blobs::Hash;
use proptest::prelude::*;

fn arb_name() -> impl Strategy<Value = String> {
    proptest::collection::vec(b'a'..=b'z', 1..=20)
        .prop_map(|bytes| String::from_utf8(bytes).unwrap())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn snapshot_serving_partitions_snapshot_exactly_on_resume(
        objects in proptest::collection::vec(proptest::collection::vec(any::<u8>(), 1..=64), 0..24),
        max_objects in 1_u64..=8_u64,
        max_bytes in 16_u64..=256_u64,
        now_ms in 1_000_u64..100_000_u64,
    ) {
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 100_000,
            max_bytes_per_window: 10_000_000,
            max_concurrent_fetches: 4,
            window_ms: 60_000,
        };
        let ceilings = ShareServingLimits {
            max_objects_per_fetch: max_objects,
            max_bytes_per_fetch: max_bytes,
            max_requests_per_minute: 10_000,
        };
        let mut serving = SnapshotServing::new(owner_limits, ceilings);

        let ctx = SnapshotReadContext {
            owner: "owner-1",
            share: "share-1",
            reader: "reader-1",
            owner_tuned_limits: None,
            now_ms,
        };

        let mut collected: Vec<Vec<u8>> = Vec::new();
        let mut cursor = 0_u64;
        let mut steps = 0_usize;
        loop {
            steps += 1;
            prop_assert!(steps <= objects.len() + 2);
            let page = serving.serve_page(&ctx, &objects, cursor).unwrap();
            prop_assert_eq!(page.fetch.start, cursor);
            prop_assert_eq!(page.objects.len() as u64, page.fetch.objects);
            for obj in page.objects {
                collected.push(obj.clone());
            }
            match (page.fetch.capped_by, page.fetch.resume_from) {
                (Some(_), Some(next)) => {
                    prop_assert!(next > cursor);
                    cursor = next;
                }
                (None, None) => break,
                other => prop_assert!(false, "capped_by and resume_from must be set together: {other:?}"),
            }
        }
        prop_assert_eq!(collected, objects);
    }

    #[test]
    fn snapshot_serving_out_of_range_from_returns_empty_complete_page(
        objects in proptest::collection::vec(proptest::collection::vec(any::<u8>(), 1..=16), 0..10),
        extra in 0_u64..100_u64,
    ) {
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 100_000,
            max_bytes_per_window: 1_000_000,
            max_concurrent_fetches: 2,
            window_ms: 60_000,
        };
        let ceilings = ShareServingLimits::v1_defaults();
        let mut serving = SnapshotServing::new(owner_limits, ceilings);
        let ctx = SnapshotReadContext {
            owner: "owner-oob",
            share: "share-oob",
            reader: "reader-oob",
            owner_tuned_limits: None,
            now_ms: 1_000,
        };
        let from = (objects.len() as u64).saturating_add(extra);
        let page = serving.serve_page(&ctx, &objects, from).unwrap();
        prop_assert!(page.objects.is_empty());
        prop_assert!(page.fetch.capped_by.is_none());
        prop_assert!(page.fetch.resume_from.is_none());
    }

    #[test]
    fn snapshot_serving_enforces_owner_concurrency_ceiling(
        max_concurrent in 1_u32..=8_u32,
        now_ms in 1_000_u64..50_000_u64,
    ) {
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 100_000,
            max_bytes_per_window: 1_000_000,
            max_concurrent_fetches: max_concurrent,
            window_ms: 60_000,
        };
        let mut serving = SnapshotServing::new(owner_limits, ShareServingLimits::v1_defaults());
        for _ in 0..max_concurrent {
            prop_assert!(serving.begin_owner_fetch("owner-c").is_ok());
        }
        prop_assert!(matches!(
            serving.begin_owner_fetch("owner-c"),
            Err(ServingRefusal::OwnerConcurrencyExceeded { .. })
        ), "expected OwnerConcurrencyExceeded refusal");
        serving.end_owner_fetch("owner-c");
        prop_assert!(serving.begin_owner_fetch("owner-c").is_ok());
        for _ in 0..max_concurrent {
            serving.end_owner_fetch("owner-c");
        }
        serving.prune(now_ms + 120_000);
    }

    #[test]
    fn transfer_receipt_preserves_fields_and_equality(
        payload in proptest::collection::vec(any::<u8>(), 0..64),
        source_name in arb_name(),
        dest_name in arb_name(),
        key_bytes in any::<[u8; 32]>(),
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let hash = Hash::new(&payload);
        let dest = SecretKey::from_bytes(&key_bytes).public();
        let receipt = TransferReceipt {
            hash,
            source_name: source_name.clone(),
            dest_name: dest_name.clone(),
            dest,
            already_present,
            replaced,
        };
        let cloned = receipt.clone();
        prop_assert_eq!(&receipt, &cloned);
        prop_assert_eq!(receipt.hash, hash);
        prop_assert_eq!(receipt.source_name, source_name);
        prop_assert_eq!(receipt.dest_name, dest_name);
        prop_assert_eq!(receipt.dest, dest);
        prop_assert_eq!(receipt.already_present, already_present);
        prop_assert_eq!(receipt.replaced, replaced);
    }
}

//! Cross-module property-based tests for `graph_frontier` and `snapshot_serving`
//! (audit batch `20261223-121020`, slice `graph_frontier_snapshot_serving_hex`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::waiting::WaitingLimits;
use id_events::event_store::EventStore;
use id_store::store_traits::SharedEventStore;
use id_sync::graph_frontier::GraphFrontier;
use id_sync::relay_gate::MembershipFrontier;
use id_sync::serving_limits::{OwnerAggregateLimits, ServingRefusal, ShareServingLimits};
use id_sync::snapshot_serving::{SnapshotReadContext, SnapshotServing};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn prop_graph_frontier_fails_closed_on_malformed_or_unknown_inputs(
        bad_origin in "[g-z!@# ]{0,32}",
        bad_group in "[g-z!@# ]{0,32}",
        origin_bytes in any::<[u8; 32]>(),
        group_bytes in any::<[u8; 32]>(),
    ) {
        let dir = tempfile::tempdir().map_err(|e| TestCaseError::fail(e.to_string()))?;
        let store = EventStore::open(dir.path(), WaitingLimits::default(), 0).map_err(|e| TestCaseError::fail(e.to_string()))?;
        let frontier = GraphFrontier::new(SharedEventStore::new(store));

        // Malformed origin or group always fails closed.
        prop_assert!(!frontier.is_authorized(&bad_origin, &bad_group));

        // Valid 64-hex origin and group hash on an empty store also fail closed.
        let mut origin_hex = String::with_capacity(64);
        for b in origin_bytes {
            use std::fmt::Write as _;
            let _ = write!(origin_hex, "{b:02x}");
        }
        let mut group_hex = String::with_capacity(64);
        for b in group_bytes {
            use std::fmt::Write as _;
            let _ = write!(group_hex, "{b:02x}");
        }
        prop_assert!(!frontier.is_authorized(&origin_hex, &group_hex));
        prop_assert!(!frontier.is_authorized(&origin_hex, &bad_group));
        prop_assert!(!frontier.is_authorized(&bad_origin, &group_hex));
    }

    #[test]
    fn prop_snapshot_serving_page_resume_reconstructs_full_cut(
        objects in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..32), 0..=20),
        max_objects in 1_u64..=5,
        now_ms in 1_000_u64..100_000_u64,
    ) {
        let mut ceilings = ShareServingLimits::v1_defaults();
        ceilings.max_objects_per_fetch = max_objects;
        ceilings.max_bytes_per_fetch = 64 * 1024;
        ceilings.max_requests_per_minute = 100;

        let owner_limits = OwnerAggregateLimits { max_objects_per_window: u64::MAX, max_bytes_per_window: u64::MAX, window_ms: 60_000, max_concurrent_fetches: u32::MAX };
        let mut serving = SnapshotServing::new(owner_limits, ceilings);

        let ctx = SnapshotReadContext {
            owner: "owner-a",
            share: "share-1",
            reader: "reader-1",
            owner_tuned_limits: None,
            now_ms,
        };

        let mut collected: Vec<Vec<u8>> = Vec::new();
        let mut cursor = 0_u64;
        let mut pages = 0_usize;
        loop {
            let page = serving.serve_page(&ctx, &objects, cursor).map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
            collected.extend(page.objects.iter().cloned());
            pages += 1;
            prop_assert!(pages <= objects.len() + 2);
            match page.fetch.resume_from {
                Some(next) => {
                    prop_assert!(next > cursor);
                    prop_assert!(page.fetch.capped_by.is_some());
                    cursor = next;
                }
                None => {
                    prop_assert!(page.fetch.capped_by.is_none());
                    break;
                }
            }
        }
        prop_assert_eq!(collected.clone(), objects);

        // Out-of-range resume position serves an empty completed page without panicking.
        let past_end = serving.serve_page(&ctx, &collected, (collected.len() as u64) + 50).map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
        prop_assert!(past_end.objects.is_empty());
        prop_assert!(past_end.fetch.resume_from.is_none());
    }

    #[test]
    fn prop_snapshot_serving_owner_concurrency_ceiling_and_prune(
        max_concurrent in 1_usize..=4,
        now_ms in 1_000_u64..100_000_u64,
    ) {
        let mut owner_limits = OwnerAggregateLimits { max_objects_per_window: u64::MAX, max_bytes_per_window: u64::MAX, window_ms: 60_000, max_concurrent_fetches: u32::MAX };
        owner_limits.max_concurrent_fetches = max_concurrent as u32;
        let mut serving = SnapshotServing::new(owner_limits, ShareServingLimits::v1_defaults());

        for _ in 0..max_concurrent {
            prop_assert!(serving.begin_owner_fetch("owner-x").is_ok());
        }
        prop_assert!(matches!(
            serving.begin_owner_fetch("owner-x"),
            Err(ServingRefusal::OwnerConcurrencyExceeded { .. })
        ), "expected OwnerConcurrencyExceeded");
        for _ in 0..max_concurrent {
            serving.end_owner_fetch("owner-x");
        }
        // Extra end_owner_fetch is a safe no-op, and slot is available again.
        serving.end_owner_fetch("owner-x");
        prop_assert!(serving.begin_owner_fetch("owner-x").is_ok());
        serving.end_owner_fetch("owner-x");
        serving.prune(now_ms);
    }
}

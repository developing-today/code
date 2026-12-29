//! Cross-module property-based tests for `graph_frontier`, `log_sync`, and `snapshot_serving`.
//!
//! Producer batch `20261223-222650` (Rank #3, seed `c285782852773acd`).
//! Refs #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::waiting::WaitingLimits;
use id_events::event_store::EventStore;
use id_store::store_traits::SharedEventStore;
use id_sync::graph_frontier::GraphFrontier;
use id_sync::log_sync::{SESSION_DEADLINE, SYNC_ALPN, SYNC_ALPN_V2, Tally};
use id_sync::relay_gate::MembershipFrontier;
use id_sync::serving_limits::{OwnerAggregateLimits, ShareServingLimits};
use id_sync::snapshot_serving::{SnapshotReadContext, SnapshotServing};
use proptest::prelude::*;
use std::time::Duration;

fn generous_owner_limits(max_concurrent: u32) -> OwnerAggregateLimits {
    OwnerAggregateLimits {
        max_objects_per_window: 1_000_000,
        max_bytes_per_window: 100_000_000,
        window_ms: 60_000,
        max_concurrent_fetches: max_concurrent,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `GraphFrontier` fails closed on arbitrary malformed or unknown origin/group pairs
    /// against an empty shared event store.
    #[test]
    fn graph_frontier_empty_store_fails_closed_for_arbitrary_inputs(
        origin in "[0-9a-fA-Z_-]{0,64}",
        group in "[0-9a-fA-Z_-]{0,64}",
    ) {
        let dir = tempfile::tempdir().unwrap();
        let store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
        let frontier = GraphFrontier::new(SharedEventStore::new(store));
        prop_assert!(!frontier.is_authorized(&origin, &group));
    }

    /// `log_sync::Tally` preserves field equality and default zeros alongside the
    /// protocol ALPN and session deadline constants.
    #[test]
    fn log_sync_tally_invariants_and_protocol_constants(
        accepted in any::<u32>(),
        duplicates in any::<u32>(),
        held in any::<u32>(),
        refused in any::<u32>(),
        forks in any::<u32>(),
        voided in any::<u32>(),
    ) {
        prop_assert_eq!(SYNC_ALPN, b"/id-sync/1");
        prop_assert_eq!(SYNC_ALPN_V2, b"/id-sync/2");
        prop_assert_eq!(SESSION_DEADLINE, Duration::from_secs(60));

        let zero = Tally::default();
        prop_assert_eq!(zero.accepted, 0);
        prop_assert_eq!(zero.duplicates, 0);
        prop_assert_eq!(zero.held, 0);
        prop_assert_eq!(zero.refused, 0);
        prop_assert_eq!(zero.forks, 0);
        prop_assert_eq!(zero.voided, 0);

        let tally = Tally {
            accepted,
            duplicates,
            held,
            refused,
            forks,
            voided,
        };
        let cloned = tally.clone();
        prop_assert_eq!(tally, cloned);
    }

    /// `SnapshotServing::serve_page` reconstructs any snapshot exactly across chunked
    /// resume pages without loss, duplication, or non-monotonic cursors.
    #[test]
    fn snapshot_serving_paginated_resume_reconstructs_exact_snapshot(
        snapshot in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..=40), 0..=24),
        max_objects in 1u64..=6,
        max_bytes in 1u64..=48,
    ) {
        let ceilings = ShareServingLimits {
            max_objects_per_fetch: max_objects,
            max_bytes_per_fetch: max_bytes,
            max_requests_per_minute: 1000,
        };
        let mut serving = SnapshotServing::new(generous_owner_limits(8), ceilings);
        let ctx = SnapshotReadContext {
            owner: "owner-xmod",
            share: "share-xmod",
            reader: "reader-xmod",
            owner_tuned_limits: None,
            now_ms: 10_000,
        };

        let mut reconstructed: Vec<Vec<u8>> = Vec::new();
        let mut from = 0u64;
        let mut steps = 0usize;

        loop {
            steps += 1;
            prop_assert!(steps <= snapshot.len() + 2);

            let page = serving.serve_page(&ctx, &snapshot, from).unwrap();
            prop_assert_eq!(page.fetch.start, from);
            prop_assert_eq!(
                page.fetch.objects,
                u64::try_from(page.objects.len()).unwrap()
            );
            prop_assert_eq!(page.fetch.capped_by.is_some(), page.fetch.resume_from.is_some());

            let page_bytes: u64 = page
                .objects
                .iter()
                .map(|o| u64::try_from(o.len()).unwrap())
                .sum();
            prop_assert_eq!(page.fetch.bytes, page_bytes);
            prop_assert!(page.fetch.objects <= max_objects);
            if page.objects.len() > 1 {
                prop_assert!(page_bytes <= max_bytes);
            }

            reconstructed.extend(page.objects.iter().cloned());
            match page.fetch.resume_from {
                Some(next) => {
                    prop_assert!(next > from);
                    from = next;
                }
                None => break,
            }
        }

        prop_assert_eq!(reconstructed, snapshot);
    }

    /// `SnapshotServing` enforces owner concurrency caps cleanly and handles out-of-range
    /// resume cursors by returning an empty complete page without panicking.
    #[test]
    fn snapshot_serving_owner_concurrency_and_out_of_range_resume_bounds(
        snapshot in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..=16), 0..=12),
        max_conc in 1u32..=6,
        extra_offset in 0u64..=500,
    ) {
        let mut serving =
            SnapshotServing::new(generous_owner_limits(max_conc), ShareServingLimits::v1_defaults());

        for _ in 0..max_conc {
            prop_assert!(serving.begin_owner_fetch("owner-conc").is_ok());
        }
        prop_assert!(serving.begin_owner_fetch("owner-conc").is_err());

        serving.end_owner_fetch("owner-conc");
        prop_assert!(serving.begin_owner_fetch("owner-conc").is_ok());
        // Free the held fetch slot: `serve_page` counts against the same
        // owner concurrency budget (it now fails with
        // OwnerConcurrencyExceeded at the cap).
        serving.end_owner_fetch("owner-conc");

        let ctx = SnapshotReadContext {
            owner: "owner-conc",
            share: "share-oor",
            reader: "reader-oor",
            owner_tuned_limits: None,
            now_ms: 20_000,
        };
        let from = u64::try_from(snapshot.len()).unwrap().saturating_add(extra_offset);
        let page = serving.serve_page(&ctx, &snapshot, from).unwrap();
        prop_assert!(page.objects.is_empty());
        prop_assert_eq!(page.fetch.objects, 0);
        prop_assert_eq!(page.fetch.bytes, 0);
        prop_assert!(page.fetch.resume_from.is_none());
    }
}

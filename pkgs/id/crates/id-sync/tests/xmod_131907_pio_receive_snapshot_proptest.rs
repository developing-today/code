//! Cross-module property-based tests for `pio`, `receive_budget`, and
//! `snapshot_serving` (Run 20261224-131907, Refs #4406, #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use proptest::prelude::*;

use id_sync::pio::{
    Interest, PioAnnouncement, bind_hash, overlap, read_cap_hash, reconcile,
};
use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};
use id_sync::serving_limits::{OwnerAggregateLimits, ShareServingLimits};
use id_sync::snapshot_serving::{SnapshotReadContext, SnapshotServing};

proptest! {
    #[test]
    fn pio_overlap_and_reconcile_match_exact_set_differences(
        ns in "[a-z]{1,8}",
        topic_a in "[a-z]{1,8}",
        topic_b in "[a-z]{1,8}",
        cap_a in prop::collection::vec(any::<u8>(), 1..32),
        cap_b in prop::collection::vec(any::<u8>(), 1..32),
        epoch in 1_u64..1000_u64,
        local_set in prop::collection::btree_set(any::<[u8; 32]>(), 0..16),
        remote_set in prop::collection::btree_set(any::<[u8; 32]>(), 0..16),
    ) {
        let cap_hash_a = read_cap_hash(&cap_a);
        let cap_hash_b = read_cap_hash(&cap_b);
        let interest_a = Interest { namespace: ns.clone(), topic: topic_a };
        let interest_b = Interest { namespace: ns, topic: topic_b };

        let ann_a = PioAnnouncement::new(&interest_a, &cap_hash_a, epoch);
        let ann_stale = PioAnnouncement::new(&interest_b, &cap_hash_b, epoch.saturating_add(1));

        let shared = overlap(
            &[(interest_a.clone(), cap_hash_a), (interest_b, cap_hash_b)],
            &[ann_a, ann_a, ann_stale],
            epoch,
        );
        prop_assert_eq!(shared, vec![bind_hash(&interest_a, &cap_hash_a)]);

        let rec = reconcile(&local_set, &remote_set, 4);
        let expected_local: BTreeSet<[u8; 32]> = local_set.difference(&remote_set).copied().collect();
        let expected_remote: BTreeSet<[u8; 32]> = remote_set.difference(&local_set).copied().collect();
        prop_assert_eq!(rec.only_local.clone(), expected_local);
        prop_assert_eq!(rec.only_remote.clone(), expected_remote);

        let rev = reconcile(&remote_set, &local_set, 4);
        prop_assert_eq!(rev.only_local, rec.only_remote);
        prop_assert_eq!(rev.only_remote, rec.only_local);
    }

    #[test]
    fn receive_budget_is_atomic_and_object_precedes_bytes(
        max_objects in 0_u64..50_u64,
        max_bytes in 0_u64..10_000_u64,
        req_objects in 0_u64..80_u64,
        req_bytes in 0_u64..15_000_u64,
    ) {
        let mut budget = ReceiveBudget::new(max_objects, max_bytes);
        let mut metrics = ReceiveHeadroomMetrics::new();

        let preflight = budget.check(req_objects, req_bytes);
        prop_assert_eq!(budget.can_accept(req_objects, req_bytes), preflight.is_ok());

        let result = budget.accept_recorded(req_objects, req_bytes, &mut metrics);
        prop_assert_eq!(result, preflight);

        match result {
            Ok(()) => {
                prop_assert_eq!(budget.remaining_objects(), max_objects - req_objects);
                prop_assert_eq!(budget.remaining_bytes(), max_bytes - req_bytes);
                prop_assert_eq!(metrics.total_pauses(), 0);
                prop_assert!(!metrics.has_recorded_events());
            }
            Err(pause) => {
                // Denied charge must leave budget completely untouched.
                prop_assert_eq!(budget.remaining_objects(), max_objects);
                prop_assert_eq!(budget.remaining_bytes(), max_bytes);
                prop_assert_eq!(metrics.total_pauses(), 1);
                prop_assert_eq!(metrics.receive_pause_count(pause), 1);
                if req_objects > max_objects {
                    prop_assert_eq!(pause, ReceivePause::ObjectLimit);
                    prop_assert_eq!(pause.code(), "object_limit");
                } else {
                    prop_assert_eq!(pause, ReceivePause::ByteLimit);
                    prop_assert_eq!(pause.code(), "byte_limit");
                }
            }
        }
    }

    #[test]
    fn snapshot_serving_paginates_completely_without_dropping_or_duplicating(
        blobs in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..64), 0..24),
        max_objects in 1_u64..6_u64,
        max_bytes in 32_u64..256_u64,
        now_ms in 1_000_u64..100_000_u64,
    ) {
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 10_000,
            max_bytes_per_window: 10_000_000,
            window_ms: 60_000,
            max_concurrent_fetches: 4,
        };
        let ceilings = ShareServingLimits {
            max_objects_per_fetch: max_objects,
            max_bytes_per_fetch: max_bytes,
            max_requests_per_minute: 120,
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
        for _ in 0..=blobs.len() {
            let page = serving.serve_page(&ctx, &blobs, cursor).unwrap();
            for item in page.objects {
                collected.push(item.clone());
            }
            if page.is_complete() {
                prop_assert!(!page.is_capped());
                prop_assert_eq!(page.resume_from(), None);
                break;
            }
            let next = page.resume_from().unwrap();
            prop_assert!(next > cursor);
            cursor = next;
        }
        prop_assert_eq!(collected.clone(), blobs);

        // Out-of-range resume cursor serves a complete empty page without panicking.
        let past_end = serving.serve_page(&ctx, &collected, u64::MAX).unwrap();
        prop_assert!(past_end.is_empty());
        prop_assert!(past_end.is_complete());
    }
}

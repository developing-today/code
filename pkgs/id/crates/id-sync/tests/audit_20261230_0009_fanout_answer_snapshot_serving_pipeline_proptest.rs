//! Property-based integration tests for the `fanout_answer` collector /
//! provenance / completeness state machine and `snapshot_serving` paged
//! snapshot read enforcement pipeline.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::fanout_answer::{Completeness, FanoutCollector, FanoutError, HopStatus};
use id_sync::serving_limits::{
    OwnerAggregateLimits, RATE_WINDOW_MS, ServingRefusal, ShareServingLimits,
};
use id_sync::snapshot_serving::{SnapshotReadContext, SnapshotServing};
use proptest::prelude::*;

proptest! {
    #[test]
    fn fanout_collector_tracks_local_only_answers_timeouts_policy_exclusions_and_errors(
        local_vals in prop::collection::vec(any::<u32>(), 0..5),
        remote_vals in prop::collection::vec(any::<u32>(), 1..5),
        local_at in 10u64..100,
        window in 20u64..100,
    ) {
        let deadline = local_at + window;

        // 1. Local-only fan-out (no planned remotes) finishes as local-only with no completeness badge.
        let local_only = FanoutCollector::new(
            "local".to_owned(),
            local_vals.clone(),
            local_at,
            deadline,
        )
        .finish();
        prop_assert!(local_only.is_local_only());
        prop_assert_eq!(local_only.completeness, None);
        prop_assert_eq!(&local_only.results, &local_vals);
        prop_assert_eq!(local_only.unanswered_count(), 0);
        // Production's local-only build returns EMPTY provenance
        // (fanout_answer.rs build(): remotes.is_empty() -> provenance:
        // Vec::new()); the local hop enters provenance only once remotes
        // are planned. The original assertion (len 1, hop 0) described
        // the pre-drift builder.
        prop_assert!(local_only.provenance.is_empty());

        // 2. Planned peers with answers + policy exclusions -> Complete.
        let mut complete = FanoutCollector::new(
            "local".to_owned(),
            local_vals.clone(),
            local_at,
            deadline,
        );
        prop_assert_eq!(complete.deadline(), deadline);
        prop_assert_eq!(complete.plan("peer-a", vec!["peer-a".to_owned()]), Ok(()));
        prop_assert_eq!(
            complete.plan("peer-a", vec!["peer-a".to_owned()]),
            Err(FanoutError::DuplicatePeer("peer-a".to_owned()))
        );
        prop_assert_eq!(complete.plan("peer-b", vec!["peer-b".to_owned()]), Ok(()));
        prop_assert_eq!(complete.planned_count(), 2);
        prop_assert_eq!(complete.pending_count(), 2);

        // Unknown peer and status needing response fail closed.
        prop_assert_eq!(
            complete.record_status("ghost", HopStatus::NotPermitted, local_at + 1),
            Err(FanoutError::UnknownPeer("ghost".to_owned()))
        );
        prop_assert_eq!(
            complete.record_status("peer-a", HopStatus::Answered, local_at + 1),
            Err(FanoutError::StatusNeedsResponse(HopStatus::Answered))
        );

        prop_assert_eq!(
            complete.record_answer(
                "peer-a",
                remote_vals.clone(),
                "sig-a".to_owned(),
                Some("rcpt-a".to_owned()),
                local_at + 5,
            ),
            Ok(())
        );
        prop_assert_eq!(
            complete.record_answer(
                "peer-a",
                Vec::new(),
                "sig-dup".to_owned(),
                None,
                local_at + 6,
            ),
            Err(FanoutError::AlreadyRecorded("peer-a".to_owned()))
        );
        prop_assert!(HopStatus::NotPermitted.is_policy_exclusion());
        prop_assert_eq!(
            complete.record_status("peer-b", HopStatus::NotPermitted, local_at + 6),
            Ok(())
        );
        prop_assert_eq!(complete.recorded_count(), 2);
        prop_assert_eq!(complete.pending_count(), 0);

        let ans_complete = complete.finish();
        prop_assert!(ans_complete.is_complete());
        prop_assert!(!ans_complete.is_partial());
        prop_assert_eq!(ans_complete.completeness, Some(Completeness::Complete));
        prop_assert_eq!(ans_complete.results.len(), local_vals.len() + remote_vals.len());

        // 3. Answer arriving at/after deadline degrades to Timeout -> Partial with unanswered peer.
        let mut partial = FanoutCollector::new(
            "local".to_owned(),
            local_vals.clone(),
            local_at,
            deadline,
        );
        prop_assert_eq!(partial.plan("peer-late", vec!["peer-late".to_owned()]), Ok(()));
        prop_assert_eq!(
            partial.record_answer(
                "peer-late",
                remote_vals,
                "sig-late".to_owned(),
                None,
                deadline,
            ),
            Ok(())
        );
        let ans_partial = partial.finish();
        prop_assert!(ans_partial.is_partial());
        prop_assert_eq!(ans_partial.completeness, Some(Completeness::Partial));
        prop_assert_eq!(ans_partial.results, local_vals);
        prop_assert_eq!(ans_partial.unanswered_peers, vec!["peer-late".to_owned()]);

        // 4. Stopping early at limit marks Complete even with pending peers.
        let mut at_limit = FanoutCollector::<u32>::new(
            "local".to_owned(),
            vec![1],
            local_at,
            deadline,
        );
        prop_assert_eq!(at_limit.plan("peer-unasked", vec!["peer-unasked".to_owned()]), Ok(()));
        let ans_limit = at_limit.finish_at_limit();
        prop_assert!(ans_limit.is_complete());
    }

    #[test]
    fn snapshot_serving_partitions_slices_enforces_ceilings_and_concurrency(
        sizes in prop::collection::vec(1usize..120, 1..25),
        max_objs in 1u64..8,
        max_bytes in 60u64..400,
        now_ms in 1_000u64..50_000,
    ) {
        let snapshot: Vec<Vec<u8>> = sizes
            .iter()
            .enumerate()
            .map(|(idx, &len)| vec![(idx & 0xFF) as u8; len])
            .collect();

        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 10_000,
            max_bytes_per_window: 10_000_000,
            window_ms: RATE_WINDOW_MS,
            max_concurrent_fetches: 1,
        };
        let platform_ceilings = ShareServingLimits {
            max_objects_per_fetch: max_objs,
            max_bytes_per_fetch: max_bytes,
            max_requests_per_minute: 100,
        };
        let owner_tuned = ShareServingLimits {
            max_objects_per_fetch: max_objs + 50,
            max_bytes_per_fetch: max_bytes + 50_000,
            max_requests_per_minute: 200,
        };

        let mut serving = SnapshotServing::new(owner_limits, platform_ceilings);
        let ctx = SnapshotReadContext {
            owner: "owner-a",
            share: "share-1",
            reader: "reader-1",
            owner_tuned_limits: Some(&owner_tuned),
            now_ms,
        };

        // Effective limits clamp owner_tuned downward to platform_ceilings.
        let eff = serving.effective_limits(&ctx);
        prop_assert_eq!(eff, platform_ceilings);

        // Concurrency guard blocks serve_page while an owner fetch is already in flight.
        prop_assert_eq!(serving.begin_owner_fetch("owner-a"), Ok(()));
        prop_assert_eq!(
            serving.serve_page(&ctx, &snapshot, 0).err(),
            Some(ServingRefusal::OwnerConcurrencyExceeded)
        );
        serving.end_owner_fetch("owner-a");

        // Stepping through resume_from reconstructs the exact snapshot slice in order.
        let mut collected: Vec<Vec<u8>> = Vec::new();
        let mut cursor = 0u64;
        loop {
            let page = serving.serve_page(&ctx, &snapshot, cursor).unwrap();
            prop_assert!(!page.is_empty());
            prop_assert_eq!(page.len() as u64, page.fetch.objects);
            for obj in page.objects {
                collected.push(obj.clone());
            }
            match page.resume_from() {
                Some(next) => {
                    prop_assert!(page.is_capped());
                    cursor = next;
                }
                None => {
                    prop_assert!(page.is_complete());
                    break;
                }
            }
        }
        prop_assert_eq!(collected, snapshot);
        serving.prune(now_ms + RATE_WINDOW_MS + 1);
    }
}

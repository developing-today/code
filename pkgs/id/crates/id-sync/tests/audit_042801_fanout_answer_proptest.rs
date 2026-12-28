//! Property-based audit suite for `id-sync::fanout_answer` (#11414, #10249).
//!
//! Covers `HopStatus` 3-way partition and JSON round-trip, v1 local-only
//! field omission, deadline cutoff and `Completeness` classification,
//! `finish` vs. `finish_at_limit` semantics, and collector error paths
//! (Refs #11414, #10249, #4406).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::fanout_answer::{
    Completeness, FanoutAnswer, FanoutCollector, FanoutError, HopStatus,
};
use proptest::prelude::*;

fn arb_hop_status() -> impl Strategy<Value = HopStatus> {
    prop_oneof![
        Just(HopStatus::Answered),
        Just(HopStatus::Empty),
        Just(HopStatus::NotPermitted),
        Just(HopStatus::Ineligible),
        Just(HopStatus::Timeout),
        Just(HopStatus::Unavailable),
        Just(HopStatus::Refused),
        Just(HopStatus::BudgetExhausted),
        Just(HopStatus::ResultEvicted),
    ]
}

fn arb_non_answer_status() -> impl Strategy<Value = HopStatus> {
    prop_oneof![
        Just(HopStatus::NotPermitted),
        Just(HopStatus::Ineligible),
        Just(HopStatus::Timeout),
        Just(HopStatus::Unavailable),
        Just(HopStatus::Refused),
        Just(HopStatus::BudgetExhausted),
        Just(HopStatus::ResultEvicted),
    ]
}

proptest! {
    #[test]
    fn prop_hop_status_exact_three_way_partition_and_serde_roundtrip(
        status in arb_hop_status(),
    ) {
        let count = usize::from(status.is_answer())
            + usize::from(status.is_policy_exclusion())
            + usize::from(status.leaves_partial());
        prop_assert_eq!(count, 1, "HopStatus must fall into exactly one partition");

        let json = serde_json::to_string(&status).expect("HopStatus serializes");
        let decoded: HopStatus = serde_json::from_str(&json).expect("HopStatus deserializes");
        prop_assert_eq!(decoded, status);
    }

    #[test]
    fn prop_local_only_fanout_omits_v2_fields_and_roundtrips(
        local_items in prop::collection::vec("[a-z0-9]{1,8}", 0..12),
        local_at in 0_u64..100_000,
        deadline in 100_000_u64..200_000,
        at_limit in any::<bool>(),
    ) {
        let collector = FanoutCollector::new(
            "local-peer".to_owned(),
            local_items.clone(),
            local_at,
            deadline,
        );
        prop_assert_eq!(collector.deadline(), deadline);
        prop_assert_eq!(collector.planned_count(), 0);
        prop_assert_eq!(collector.recorded_count(), 0);
        prop_assert_eq!(collector.pending_count(), 0);

        let answer = if at_limit {
            collector.finish_at_limit()
        } else {
            collector.finish()
        };
        prop_assert!(answer.is_local_only());
        prop_assert!(!answer.is_complete());
        prop_assert!(!answer.is_partial());
        prop_assert_eq!(answer.completeness, None);
        prop_assert!(answer.provenance.is_empty());
        prop_assert!(answer.unanswered_peers.is_empty());
        prop_assert_eq!(answer.unanswered_count(), 0);
        prop_assert_eq!(&answer.results, &local_items);

        let json = serde_json::to_string(&answer).expect("FanoutAnswer serializes");
        prop_assert!(!json.contains("completeness"));
        prop_assert!(!json.contains("provenance"));
        prop_assert!(!json.contains("unanswered_peers"));

        let decoded: FanoutAnswer<String> =
            serde_json::from_str(&json).expect("FanoutAnswer deserializes");
        prop_assert_eq!(decoded, answer);
    }

    #[test]
    fn prop_deadline_cutoff_and_completeness_semantics(
        local_items in prop::collection::vec("[a-z]{1,6}", 0..4),
        deadline in 1_000_u64..10_000,
        peer_actions in prop::collection::vec(
            (
                0_u8..4,
                prop::collection::vec("[a-z]{1,6}", 0..4),
                arb_non_answer_status(),
                0_u64..500,
            ),
            1..10,
        ),
    ) {
        let mut collector = FanoutCollector::new(
            "origin".to_owned(),
            local_items.clone(),
            100,
            deadline,
        );
        for idx in 0..peer_actions.len() {
            let peer = format!("peer-{idx}");
            collector
                .plan(&peer, vec!["origin".to_owned(), peer.clone()])
                .expect("unique peer plan succeeds");
        }

        let mut expected_results = local_items;
        let mut expected_unanswered = Vec::new();
        for (idx, (kind, items, status, delta)) in peer_actions.into_iter().enumerate() {
            let peer = format!("peer-{idx}");
            match kind {
                // On-time answer (at < deadline)
                0 => {
                    let at = deadline - 1 - (delta % 500);
                    collector
                        .record_answer(&peer, items.clone(), format!("sig-{idx}"), None, at)
                        .expect("record_answer succeeds");
                    expected_results.extend(items);
                }
                // Late answer (at >= deadline) -> downgraded to Timeout
                1 => {
                    let at = deadline + delta;
                    collector
                        .record_answer(&peer, items, format!("sig-{idx}"), None, at)
                        .expect("late record_answer succeeds");
                    expected_unanswered.push(peer);
                }
                // Explicit non-answer status
                2 => {
                    let at = deadline.saturating_sub(1);
                    collector
                        .record_status(&peer, status, at)
                        .expect("record_status succeeds");
                    if status.leaves_partial() {
                        expected_unanswered.push(peer);
                    }
                }
                // Unrecorded -> Timeout on finish()
                _ => {
                    expected_unanswered.push(peer);
                }
            }
        }

        let answer = collector.finish();
        prop_assert!(!answer.is_local_only());
        prop_assert_eq!(&answer.results, &expected_results);
        prop_assert_eq!(&answer.unanswered_peers, &expected_unanswered);
        prop_assert_eq!(answer.unanswered_count(), expected_unanswered.len());
        if expected_unanswered.is_empty() {
            prop_assert!(answer.is_complete());
            prop_assert_eq!(answer.completeness, Some(Completeness::Complete));
        } else {
            prop_assert!(answer.is_partial());
            prop_assert_eq!(answer.completeness, Some(Completeness::Partial));
        }
        // Provenance hop indices must be strictly 0..=N.
        for (i, entry) in answer.provenance.iter().enumerate() {
            prop_assert_eq!(entry.hop_index as usize, i);
        }
    }

    #[test]
    fn prop_finish_at_limit_omits_unrecorded_peers_while_finish_times_them_out(
        total_peers in 2_usize..=10,
        recorded_peers in 1_usize..=9,
    ) {
        let k = recorded_peers.min(total_peers - 1);
        let deadline = 5_000_u64;

        let mut c_limit = FanoutCollector::new("me".to_owned(), vec![1_u32], 10, deadline);
        let mut c_full = FanoutCollector::new("me".to_owned(), vec![1_u32], 10, deadline);
        for idx in 0..total_peers {
            let peer = format!("p-{idx}");
            c_limit.plan(&peer, vec!["me".to_owned(), peer.clone()]).unwrap();
            c_full.plan(&peer, vec!["me".to_owned(), peer.clone()]).unwrap();
        }
        for idx in 0..k {
            let peer = format!("p-{idx}");
            c_limit
                .record_answer(&peer, vec![idx as u32], format!("s-{idx}"), None, 100)
                .unwrap();
            c_full
                .record_answer(&peer, vec![idx as u32], format!("s-{idx}"), None, 100)
                .unwrap();
        }

        let ans_limit = c_limit.finish_at_limit();
        prop_assert!(ans_limit.is_complete());
        prop_assert_eq!(ans_limit.unanswered_count(), 0);
        prop_assert_eq!(ans_limit.provenance.len(), k + 1);

        let ans_full = c_full.finish();
        prop_assert!(ans_full.is_partial());
        prop_assert_eq!(ans_full.unanswered_count(), total_peers - k);
        prop_assert_eq!(ans_full.provenance.len(), total_peers + 1);
        for entry in &ans_full.provenance[k + 1..] {
            prop_assert_eq!(entry.status, HopStatus::Timeout);
            prop_assert_eq!(entry.generated_at, deadline);
        }
    }

    #[test]
    fn prop_collector_error_paths_and_counter_invariants(
        n in 1_usize..=8,
    ) {
        let mut collector: FanoutCollector<u32> =
            FanoutCollector::new("me".to_owned(), Vec::new(), 10, 5_000);
        for idx in 0..n {
            let peer = format!("p-{idx}");
            prop_assert_eq!(collector.plan(&peer, vec![peer.clone()]), Ok(()));
            prop_assert_eq!(
                collector.plan(&peer, vec![peer.clone()]),
                Err(FanoutError::DuplicatePeer(peer.clone()))
            );
            prop_assert_eq!(
                collector.planned_count(),
                collector.recorded_count() + collector.pending_count()
            );
        }

        prop_assert_eq!(
            collector.record_status("unknown", HopStatus::Unavailable, 20),
            Err(FanoutError::UnknownPeer("unknown".to_owned()))
        );
        prop_assert_eq!(
            collector.record_status("p-0", HopStatus::Answered, 20),
            Err(FanoutError::StatusNeedsResponse(HopStatus::Answered))
        );
        prop_assert_eq!(
            collector.record_status("p-0", HopStatus::Empty, 20),
            Err(FanoutError::StatusNeedsResponse(HopStatus::Empty))
        );

        prop_assert_eq!(
            collector.record_answer("p-0", vec![42], "sig".to_owned(), None, 20),
            Ok(())
        );
        prop_assert_eq!(collector.recorded_count(), 1);
        prop_assert_eq!(collector.pending_count(), n - 1);
        prop_assert_eq!(
            collector.record_answer("p-0", vec![99], "sig2".to_owned(), None, 30),
            Err(FanoutError::AlreadyRecorded("p-0".to_owned()))
        );
    }
}

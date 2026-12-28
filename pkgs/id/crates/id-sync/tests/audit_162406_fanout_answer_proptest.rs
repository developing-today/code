//! Property-based tests for `fanout_answer` (#11414).
//!
//! Covers `HopStatus` partition predicates, v1 local-only serde round-trips,
//! `FanoutCollector` plan-order preservation under arbitrary recording orders,
//! deadline timeout cutoffs, policy exclusion vs. partial completeness,
//! `finish_at_limit`, and error rejection paths.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::fanout_answer::{Completeness, FanoutAnswer, FanoutCollector, FanoutError, HopStatus};
use proptest::prelude::*;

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

#[derive(Debug, Clone)]
enum PeerAction {
    Answer { results: Vec<u32>, at: u64 },
    Status { status: HopStatus, at: u64 },
    Silent,
}

fn arb_peer_action(deadline: u64) -> impl Strategy<Value = PeerAction> {
    prop_oneof![
        (
            prop::collection::vec(any::<u32>(), 0..=3),
            0u64..=(deadline + 100)
        )
            .prop_map(|(results, at)| PeerAction::Answer { results, at }),
        (arb_non_answer_status(), 0u64..=deadline)
            .prop_map(|(status, at)| PeerAction::Status { status, at }),
        Just(PeerAction::Silent),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn hop_status_predicates_partition_all_variants(status in prop_oneof![
        Just(HopStatus::Answered),
        Just(HopStatus::Empty),
        arb_non_answer_status(),
    ]) {
        let count = usize::from(status.is_answer())
            + usize::from(status.is_policy_exclusion())
            + usize::from(status.leaves_partial());
        prop_assert_eq!(count, 1);
    }

    #[test]
    fn local_only_fanout_produces_v1_serde_roundtrip(
        local in prop::collection::vec(any::<u32>(), 0..=8),
        local_at in 0u64..=10_000,
        deadline in 0u64..=10_000,
    ) {
        let collector = FanoutCollector::new("local".to_owned(), local.clone(), local_at, deadline);
        prop_assert_eq!(collector.deadline(), deadline);
        prop_assert_eq!(collector.planned_count(), 0);
        prop_assert_eq!(collector.recorded_count(), 0);
        prop_assert_eq!(collector.pending_count(), 0);

        let answer = collector.finish();
        prop_assert!(answer.is_local_only());
        prop_assert!(!answer.is_complete());
        prop_assert!(!answer.is_partial());
        prop_assert_eq!(answer.unanswered_count(), 0);
        prop_assert_eq!(&answer.results, &local);

        let json = serde_json::to_string(&answer).expect("serialize local-only answer");
        let back: FanoutAnswer<u32> = serde_json::from_str(&json).expect("deserialize v1 answer");
        prop_assert_eq!(back, answer);
    }

    #[test]
    fn fanout_collector_preserves_plan_order_completeness_and_deadline_cutoff(
        local in prop::collection::vec(any::<u32>(), 0..=4),
        actions in prop::collection::vec(arb_peer_action(1_000), 1..=8),
        reverse_record in any::<bool>(),
    ) {
        let deadline = 1_000u64;
        let mut collector = FanoutCollector::new("origin".to_owned(), local.clone(), 10, deadline);
        let peers: Vec<String> = (0..actions.len()).map(|i| format!("peer-{i:02}")).collect();

        for peer in &peers {
            collector
                .plan(peer, vec!["origin".to_owned(), peer.clone()])
                .expect("distinct peer must plan");
        }
        prop_assert_eq!(collector.planned_count(), peers.len());
        prop_assert_eq!(
            collector.plan(&peers[0], Vec::new()),
            Err(FanoutError::DuplicatePeer(peers[0].clone()))
        );

        let order: Vec<usize> = if reverse_record {
            (0..actions.len()).rev().collect()
        } else {
            (0..actions.len()).collect()
        };

        let mut recorded_so_far = 0usize;
        for idx in order {
            let peer = &peers[idx];
            match &actions[idx] {
                PeerAction::Answer { results, at } => {
                    collector
                        .record_answer(peer, results.clone(), format!("sig-{idx}"), None, *at)
                        .expect("first record must succeed");
                    recorded_so_far += 1;
                    prop_assert_eq!(
                        collector.record_status(peer, HopStatus::Refused, *at),
                        Err(FanoutError::AlreadyRecorded(peer.clone()))
                    );
                }
                PeerAction::Status { status, at } => {
                    collector
                        .record_status(peer, *status, *at)
                        .expect("first status must succeed");
                    recorded_so_far += 1;
                }
                PeerAction::Silent => {}
            }
            prop_assert_eq!(collector.recorded_count(), recorded_so_far);
            prop_assert_eq!(collector.pending_count(), peers.len() - recorded_so_far);
        }

        let answer = collector.finish();
        prop_assert!(!answer.is_local_only());
        prop_assert_eq!(answer.provenance.len(), peers.len() + 1);
        prop_assert_eq!(answer.provenance[0].hop_index, 0);

        let mut expected_results = local;
        let mut expected_unanswered = Vec::new();
        for (idx, action) in actions.iter().enumerate() {
            let entry = &answer.provenance[idx + 1];
            prop_assert_eq!(entry.hop_index, (idx + 1) as u32);
            prop_assert_eq!(&entry.peer_id, &peers[idx]);
            match action {
                PeerAction::Answer { results, at } if *at < deadline => {
                    expected_results.extend_from_slice(results);
                    let expected_status = if results.is_empty() {
                        HopStatus::Empty
                    } else {
                        HopStatus::Answered
                    };
                    prop_assert_eq!(entry.status, expected_status);
                    prop_assert!(entry.responder_signature.is_some());
                }
                PeerAction::Answer { .. } | PeerAction::Silent => {
                    prop_assert_eq!(entry.status, HopStatus::Timeout);
                    prop_assert_eq!(&entry.responder_signature, &None);
                    expected_unanswered.push(peers[idx].clone());
                }
                PeerAction::Status { status, .. } => {
                    prop_assert_eq!(entry.status, *status);
                    if status.leaves_partial() {
                        expected_unanswered.push(peers[idx].clone());
                    }
                }
            }
        }

        prop_assert_eq!(&answer.results, &expected_results);
        prop_assert_eq!(&answer.unanswered_peers, &expected_unanswered);
        prop_assert_eq!(answer.unanswered_count(), expected_unanswered.len());
        if expected_unanswered.is_empty() {
            prop_assert_eq!(answer.completeness, Some(Completeness::Complete));
            prop_assert!(answer.is_complete());
        } else {
            prop_assert_eq!(answer.completeness, Some(Completeness::Partial));
            prop_assert!(answer.is_partial());
        }

        // JSON round-trip preserves full FanoutAnswer.
        let json = serde_json::to_string(&answer).expect("serialize fanout answer");
        let round: FanoutAnswer<u32> = serde_json::from_str(&json).expect("deserialize fanout answer");
        prop_assert_eq!(round, answer);
    }

    #[test]
    fn finish_at_limit_omits_unasked_peers_and_rejects_misuse(
        planned in 1usize..=6,
        answered in 0usize..=6,
    ) {
        let answered = answered.min(planned);
        let mut collector = FanoutCollector::new("origin".to_owned(), Vec::<u32>::new(), 0, 500);
        for i in 0..planned {
            collector.plan(&format!("p-{i}"), vec!["origin".to_owned()]).unwrap();
        }
        prop_assert_eq!(
            collector.record_status("unknown", HopStatus::Timeout, 10),
            Err(FanoutError::UnknownPeer("unknown".to_owned()))
        );
        prop_assert_eq!(
            collector.record_status("p-0", HopStatus::Answered, 10),
            Err(FanoutError::StatusNeedsResponse(HopStatus::Answered))
        );
        prop_assert_eq!(
            collector.record_status("p-0", HopStatus::Empty, 10),
            Err(FanoutError::StatusNeedsResponse(HopStatus::Empty))
        );

        for i in 0..answered {
            collector
                .record_answer(&format!("p-{i}"), vec![i as u32], "sig".to_owned(), None, 50)
                .unwrap();
        }

        let answer = collector.finish_at_limit();
        prop_assert_eq!(answer.completeness, Some(Completeness::Complete));
        prop_assert_eq!(answer.provenance.len(), answered + 1);
        prop_assert!(answer.unanswered_peers.is_empty());
    }
}

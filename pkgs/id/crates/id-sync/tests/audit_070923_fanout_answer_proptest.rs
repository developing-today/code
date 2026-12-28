#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::missing_panics_doc,
    clippy::missing_errors_doc,
    missing_docs
)]

//! Property-based tests for `id_sync::fanout_answer` (#11414).
//!
//! Covers `HopStatus` classification partitioning and JSON round-trips,
//! local-only v1 wire compatibility, `Completeness` and `unanswered_peers`
//! invariants across answer/policy-exclusion/absence outcomes, `finish_at_limit`,
//! and `FanoutCollector` error paths.

use id_sync::fanout_answer::{Completeness, FanoutCollector, FanoutError, HopStatus};
use proptest::prelude::*;

const ALL_HOP_STATUSES: [HopStatus; 9] = [
    HopStatus::Answered,
    HopStatus::Empty,
    HopStatus::NotPermitted,
    HopStatus::Ineligible,
    HopStatus::Timeout,
    HopStatus::Unavailable,
    HopStatus::Refused,
    HopStatus::BudgetExhausted,
    HopStatus::ResultEvicted,
];

#[derive(Clone, Debug)]
enum PeerAction {
    AnswerBeforeDeadline(Vec<u32>),
    AnswerAtOrAfterDeadline(Vec<u32>),
    PolicyExclusion(HopStatus),
    PartialAbsence(HopStatus),
    Unrecorded,
}

fn arb_peer_action() -> impl Strategy<Value = PeerAction> {
    prop_oneof![
        prop::collection::vec(any::<u32>(), 0..=4).prop_map(PeerAction::AnswerBeforeDeadline),
        prop::collection::vec(any::<u32>(), 0..=4).prop_map(PeerAction::AnswerAtOrAfterDeadline),
        prop_oneof![Just(HopStatus::Ineligible), Just(HopStatus::NotPermitted)]
            .prop_map(PeerAction::PolicyExclusion),
        prop_oneof![
            Just(HopStatus::Timeout),
            Just(HopStatus::Unavailable),
            Just(HopStatus::Refused),
            Just(HopStatus::BudgetExhausted),
            Just(HopStatus::ResultEvicted),
        ]
        .prop_map(PeerAction::PartialAbsence),
        Just(PeerAction::Unrecorded),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn hop_status_partition_and_json_roundtrip(idx in 0_usize..ALL_HOP_STATUSES.len()) {
        let status = ALL_HOP_STATUSES[idx];
        let flags = [
            status.is_answer(),
            status.is_policy_exclusion(),
            status.leaves_partial(),
        ];
        let true_count = flags.into_iter().filter(|&flag| flag).count();
        prop_assert_eq!(true_count, 1);

        let encoded = serde_json::to_string(&status).unwrap();
        let decoded: HopStatus = serde_json::from_str(&encoded).unwrap();
        prop_assert_eq!(decoded, status);
    }

    #[test]
    fn local_only_fanout_preserves_v1_wire_shape(
        local in prop::collection::vec(any::<u32>(), 0..=8),
        local_at in any::<u64>(),
        deadline in any::<u64>(),
    ) {
        let collector = FanoutCollector::new(String::from("local"), local.clone(), local_at, deadline);
        prop_assert_eq!(collector.deadline(), deadline);
        prop_assert_eq!(collector.planned_count(), 0);
        prop_assert_eq!(collector.recorded_count(), 0);
        prop_assert_eq!(collector.pending_count(), 0);

        let answer = collector.finish();
        prop_assert_eq!(&answer.results, &local);
        prop_assert_eq!(answer.completeness, None);
        prop_assert!(answer.provenance.is_empty());
        prop_assert!(answer.unanswered_peers.is_empty());

        let value = serde_json::to_value(&answer).unwrap();
        let obj = value.as_object().unwrap();
        prop_assert_eq!(obj.len(), 1);
        prop_assert!(obj.contains_key("results"));
    }

    #[test]
    fn completeness_and_unanswered_peers_match_hop_outcomes(
        local in prop::collection::vec(any::<u32>(), 0..=4),
        actions in prop::collection::vec(arb_peer_action(), 1..=8),
        deadline in 100_u64..=10_000_u64,
    ) {
        let mut collector = FanoutCollector::new(String::from("origin"), local.clone(), 10, deadline);
        let mut expected_results = local;
        let mut expected_unanswered = Vec::new();
        let mut expected_statuses = Vec::with_capacity(actions.len());

        for (idx, action) in actions.into_iter().enumerate() {
            let peer_id = format!("peer-{idx}");
            collector.plan(&peer_id, vec![peer_id.clone()]).unwrap();
            match action {
                PeerAction::AnswerBeforeDeadline(items) => {
                    let expected_status = if items.is_empty() {
                        HopStatus::Empty
                    } else {
                        HopStatus::Answered
                    };
                    expected_results.extend_from_slice(&items);
                    expected_statuses.push(expected_status);
                    collector
                        .record_answer(&peer_id, items, String::from("sig"), None, deadline - 1)
                        .unwrap();
                }
                PeerAction::AnswerAtOrAfterDeadline(items) => {
                    expected_unanswered.push(peer_id.clone());
                    expected_statuses.push(HopStatus::Timeout);
                    collector
                        .record_answer(&peer_id, items, String::from("sig"), None, deadline)
                        .unwrap();
                }
                PeerAction::PolicyExclusion(status) => {
                    expected_statuses.push(status);
                    collector.record_status(&peer_id, status, 20).unwrap();
                }
                PeerAction::PartialAbsence(status) => {
                    expected_unanswered.push(peer_id.clone());
                    expected_statuses.push(status);
                    collector.record_status(&peer_id, status, 20).unwrap();
                }
                PeerAction::Unrecorded => {
                    expected_unanswered.push(peer_id);
                    expected_statuses.push(HopStatus::Timeout);
                }
            }
        }

        let answer = collector.finish();
        prop_assert_eq!(answer.results, expected_results);
        prop_assert_eq!(&answer.unanswered_peers, &expected_unanswered);
        prop_assert_eq!(answer.provenance.len(), expected_statuses.len() + 1);
        prop_assert_eq!(answer.provenance[0].hop_index, 0);

        for (offset, expected_status) in expected_statuses.iter().enumerate() {
            let entry = &answer.provenance[offset + 1];
            prop_assert_eq!(entry.hop_index, u32::try_from(offset + 1).unwrap());
            prop_assert_eq!(entry.status, *expected_status);
        }

        let expected_completeness = if answer.unanswered_peers.is_empty() {
            Completeness::Complete
        } else {
            Completeness::Partial
        };
        prop_assert_eq!(answer.completeness, Some(expected_completeness));
    }

    #[test]
    fn finish_at_limit_omits_unasked_peers_and_stays_complete(
        total_peers in 2_usize..=6_usize,
        asked_offset in 1_usize..=5_usize,
        deadline in 50_u64..=5_000_u64,
    ) {
        let asked_peers = asked_offset.min(total_peers - 1);
        let mut collector = FanoutCollector::new(String::from("origin"), vec![1_u32], 5, deadline);

        for idx in 0..total_peers {
            let peer_id = format!("peer-{idx}");
            collector.plan(&peer_id, vec![peer_id.clone()]).unwrap();
        }
        for idx in 0..asked_peers {
            let peer_id = format!("peer-{idx}");
            collector
                .record_answer(&peer_id, vec![u32::try_from(idx + 10).unwrap()], String::from("sig"), None, deadline - 1)
                .unwrap();
        }
        prop_assert_eq!(collector.recorded_count(), asked_peers);
        prop_assert_eq!(collector.pending_count(), total_peers - asked_peers);

        let answer = collector.finish_at_limit();
        prop_assert_eq!(answer.completeness, Some(Completeness::Complete));
        prop_assert!(answer.unanswered_peers.is_empty());
        prop_assert_eq!(answer.provenance.len(), asked_peers + 1);
    }

    #[test]
    fn collector_error_paths_are_enforced(peer_num in 0_u32..=1_000_u32) {
        let peer = format!("peer-{peer_num}");
        let unknown = format!("unknown-{peer_num}");
        let mut collector: FanoutCollector<u32> = FanoutCollector::new(String::from("origin"), Vec::new(), 1, 100);

        collector.plan(&peer, vec![peer.clone()]).unwrap();
        prop_assert_eq!(
            collector.plan(&peer, vec![peer.clone()]),
            Err(FanoutError::DuplicatePeer(peer.clone()))
        );
        prop_assert_eq!(
            collector.record_status(&unknown, HopStatus::Unavailable, 10),
            Err(FanoutError::UnknownPeer(unknown.clone()))
        );
        prop_assert_eq!(
            collector.record_answer(&unknown, Vec::new(), String::from("sig"), None, 10),
            Err(FanoutError::UnknownPeer(unknown))
        );
        prop_assert_eq!(
            collector.record_status(&peer, HopStatus::Answered, 10),
            Err(FanoutError::StatusNeedsResponse(HopStatus::Answered))
        );
        prop_assert_eq!(
            collector.record_status(&peer, HopStatus::Empty, 10),
            Err(FanoutError::StatusNeedsResponse(HopStatus::Empty))
        );

        collector
            .record_status(&peer, HopStatus::Refused, 10)
            .unwrap();
        prop_assert_eq!(
            collector.record_status(&peer, HopStatus::Timeout, 20),
            Err(FanoutError::AlreadyRecorded(peer.clone()))
        );
        prop_assert_eq!(
            collector.record_answer(&peer, vec![1], String::from("sig"), None, 20),
            Err(FanoutError::AlreadyRecorded(peer))
        );
    }
}

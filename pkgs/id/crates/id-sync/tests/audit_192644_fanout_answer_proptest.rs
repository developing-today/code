//! Property-based tests for `id_sync::fanout_answer` (Crate Audit 1A).
//!
//! Verifies `HopStatus` 3-way partition and JSON round-trips, `FanoutCollector`
//! local-only compatibility, error paths (`DuplicatePeer`, `UnknownPeer`,
//! `AlreadyRecorded`, `StatusNeedsResponse`), deadline timeout coercion,
//! completeness/partiality invariants, and `FanoutAnswer` JSON round-trips.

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

#[derive(Clone, Debug)]
enum PeerAction {
    Answer {
        items: Vec<u32>,
        at: u64,
    },
    Status {
        status: HopStatus,
        at: u64,
    },
    Silent,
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

fn arb_peer_action() -> impl Strategy<Value = PeerAction> {
    prop_oneof![
        (prop::collection::vec(any::<u32>(), 0..=4), 1_u64..=10_000_u64)
            .prop_map(|(items, at)| PeerAction::Answer { items, at }),
        (arb_non_answer_status(), 1_u64..=10_000_u64)
            .prop_map(|(status, at)| PeerAction::Status { status, at }),
        Just(PeerAction::Silent),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn hop_status_partition_and_serde_roundtrip(status in arb_hop_status()) {
        let count = usize::from(status.is_answer())
            + usize::from(status.is_policy_exclusion())
            + usize::from(status.leaves_partial());
        prop_assert_eq!(count, 1);

        let encoded = serde_json::to_string(&status)
            .map_err(|err| TestCaseError::fail(format!("encode failed: {err}")))?;
        let decoded: HopStatus = serde_json::from_str(&encoded)
            .map_err(|err| TestCaseError::fail(format!("decode failed: {err}")))?;
        prop_assert_eq!(decoded, status);
    }

    #[test]
    fn collector_local_only_and_error_paths(
        local_items in prop::collection::vec(any::<u32>(), 0..=8),
        local_at in 0_u64..=1_000_u64,
        deadline in 1_001_u64..=10_000_u64,
    ) {
        let local_collector =
            FanoutCollector::new("local".to_owned(), local_items.clone(), local_at, deadline);
        prop_assert_eq!(local_collector.deadline(), deadline);
        prop_assert_eq!(local_collector.planned_count(), 0);
        prop_assert_eq!(local_collector.recorded_count(), 0);
        prop_assert_eq!(local_collector.pending_count(), 0);

        let local_answer = local_collector.finish();
        prop_assert!(local_answer.is_local_only());
        prop_assert_eq!(local_answer.completeness, None);
        prop_assert!(local_answer.provenance.is_empty());
        prop_assert!(local_answer.unanswered_peers.is_empty());
        prop_assert_eq!(local_answer.unanswered_count(), 0);
        prop_assert_eq!(local_answer.results, local_items);

        let mut collector: FanoutCollector<u32> =
            FanoutCollector::new("local".to_owned(), Vec::new(), local_at, deadline);
        prop_assert_eq!(
            collector.record_status("ghost", HopStatus::Unavailable, local_at),
            Err(FanoutError::UnknownPeer("ghost".to_owned()))
        );
        prop_assert_eq!(
            collector.plan("peer-a", vec!["local".to_owned(), "peer-a".to_owned()]),
            Ok(())
        );
        prop_assert_eq!(
            collector.plan("peer-a", vec!["local".to_owned(), "peer-a".to_owned()]),
            Err(FanoutError::DuplicatePeer("peer-a".to_owned()))
        );
        prop_assert_eq!(
            collector.record_status("peer-a", HopStatus::Answered, local_at),
            Err(FanoutError::StatusNeedsResponse(HopStatus::Answered))
        );
        prop_assert_eq!(
            collector.record_status("peer-a", HopStatus::Empty, local_at),
            Err(FanoutError::StatusNeedsResponse(HopStatus::Empty))
        );
        prop_assert_eq!(
            collector.record_status("peer-a", HopStatus::Refused, local_at),
            Ok(())
        );
        prop_assert_eq!(
            collector.record_status("peer-a", HopStatus::Unavailable, local_at),
            Err(FanoutError::AlreadyRecorded("peer-a".to_owned()))
        );
    }

    #[test]
    fn collector_completeness_deadline_and_provenance_invariants(
        local_items in prop::collection::vec(any::<u32>(), 0..=4),
        actions in prop::collection::vec(arb_peer_action(), 1..=6),
        deadline in 2_000_u64..=8_000_u64,
    ) {
        let mut collector = FanoutCollector::new(
            "local".to_owned(),
            local_items.clone(),
            10,
            deadline,
        );

        let mut expected_results = local_items;
        let mut expected_partial_peers: Vec<String> = Vec::new();

        for (idx, action) in actions.iter().enumerate() {
            let peer_id = format!("peer-{idx}");
            collector
                .plan(&peer_id, vec!["local".to_owned(), peer_id.clone()])
                .map_err(|err| TestCaseError::fail(format!("plan failed: {err}")))?;

            match action {
                PeerAction::Answer { items, at } => {
                    collector
                        .record_answer(
                            &peer_id,
                            items.clone(),
                            format!("sig-{idx}"),
                            None,
                            *at,
                        )
                        .map_err(|err| TestCaseError::fail(format!("record_answer failed: {err}")))?;
                    if *at >= deadline {
                        expected_partial_peers.push(peer_id);
                    } else {
                        expected_results.extend_from_slice(items);
                    }
                }
                PeerAction::Status { status, at } => {
                    collector
                        .record_status(&peer_id, *status, *at)
                        .map_err(|err| TestCaseError::fail(format!("record_status failed: {err}")))?;
                    if status.leaves_partial() {
                        expected_partial_peers.push(peer_id);
                    }
                }
                PeerAction::Silent => {
                    expected_partial_peers.push(peer_id);
                }
            }
        }

        prop_assert_eq!(collector.planned_count(), actions.len());
        let answer = collector.finish();

        prop_assert!(!answer.is_local_only());
        prop_assert_eq!(answer.provenance.len(), actions.len().saturating_add(1));
        prop_assert_eq!(answer.results.clone(), expected_results);
        prop_assert_eq!(answer.unanswered_count(), expected_partial_peers.len());
        prop_assert_eq!(answer.unanswered_peers.as_slice(), expected_partial_peers.as_slice());

        if expected_partial_peers.is_empty() {
            prop_assert!(answer.is_complete());
            prop_assert!(!answer.is_partial());
            prop_assert_eq!(answer.completeness, Some(Completeness::Complete));
        } else {
            prop_assert!(!answer.is_complete());
            prop_assert!(answer.is_partial());
            prop_assert_eq!(answer.completeness, Some(Completeness::Partial));
        }

        let json = serde_json::to_string(&answer)
            .map_err(|err| TestCaseError::fail(format!("answer encode failed: {err}")))?;
        let decoded: FanoutAnswer<u32> = serde_json::from_str(&json)
            .map_err(|err| TestCaseError::fail(format!("answer decode failed: {err}")))?;
        prop_assert_eq!(decoded, answer);
    }
}

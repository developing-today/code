#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for `id_sync::fanout_answer` (#11414).
//!
//! Covers:
//! - Mutual exclusivity and exhaustiveness of `HopStatus` classification helpers
//! - v1 local-only answer wire compatibility (omission of fan-out fields)
//! - Strict deadline enforcement in `FanoutCollector::record_answer`
//! - `record_status` rejection of answer statuses and policy vs partial completeness
//! - Plan-order provenance preservation, duplicate/unknown peer errors, and `finish_at_limit`
//! - JSON serialization round-trip fidelity for arbitrary mixed fan-out answers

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

#[derive(Clone, Debug)]
enum HopAction {
    Answer {
        results: Vec<u32>,
        sig: String,
        receipt: Option<String>,
        at: u64,
    },
    Status {
        status: HopStatus,
        at: u64,
    },
    Unrecorded,
}

fn arb_hop_action(deadline: u64) -> impl Strategy<Value = HopAction> {
    let at_strategy = prop_oneof![
        0_u64..=deadline.saturating_add(500),
        Just(deadline.saturating_sub(1)),
        Just(deadline),
        Just(deadline.saturating_add(1)),
    ];
    prop_oneof![
        (
            prop::collection::vec(any::<u32>(), 0..=4),
            "[a-z0-9]{4,12}",
            prop::option::of("[a-f0-9]{8,16}"),
            at_strategy.clone(),
        )
            .prop_map(|(results, sig, receipt, at)| HopAction::Answer {
                results,
                sig,
                receipt,
                at,
            }),
        (arb_non_answer_status(), at_strategy)
            .prop_map(|(status, at)| HopAction::Status { status, at }),
        Just(HopAction::Unrecorded),
    ]
}

proptest! {
    #[test]
    fn hop_status_partition_and_json_roundtrip(status in arb_hop_status()) {
        let flags = [
            status.is_answer(),
            status.is_policy_exclusion(),
            status.leaves_partial(),
        ];
        let true_count = flags.into_iter().filter(|&b| b).count();
        prop_assert_eq!(true_count, 1);

        let encoded = serde_json::to_string(&status).unwrap();
        let decoded: HopStatus = serde_json::from_str(&encoded).unwrap();
        prop_assert_eq!(decoded, status);
    }

    #[test]
    fn local_only_answer_omits_fanout_fields_and_roundtrips(
        local_results in prop::collection::vec(any::<u32>(), 0..=8),
        local_at in any::<u64>(),
        deadline in any::<u64>(),
        use_limit in any::<bool>(),
    ) {
        let collector = FanoutCollector::new(
            "local-node".to_owned(),
            local_results.clone(),
            local_at,
            deadline,
        );
        prop_assert_eq!(collector.deadline(), deadline);
        prop_assert_eq!(collector.planned_count(), 0);
        prop_assert_eq!(collector.recorded_count(), 0);
        prop_assert_eq!(collector.pending_count(), 0);

        let answer = if use_limit {
            collector.finish_at_limit()
        } else {
            collector.finish()
        };

        prop_assert!(answer.is_local_only());
        prop_assert!(!answer.is_complete());
        prop_assert!(!answer.is_partial());
        prop_assert_eq!(answer.unanswered_count(), 0);
        prop_assert!(answer.provenance.is_empty());
        prop_assert!(answer.unanswered_peers.is_empty());
        prop_assert_eq!(&answer.results, &local_results);

        let value = serde_json::to_value(&answer).unwrap();
        let obj = value.as_object().unwrap();
        prop_assert_eq!(obj.len(), 1);
        prop_assert!(obj.contains_key("results"));

        let decoded: FanoutAnswer<u32> = serde_json::from_value(value).unwrap();
        prop_assert_eq!(decoded, answer);
    }

    #[test]
    fn record_answer_enforces_strict_deadline_and_empty_vs_answered(
        local_results in prop::collection::vec(any::<u32>(), 0..=3),
        remote_results in prop::collection::vec(any::<u32>(), 0..=4),
        deadline in 1_u64..1_000_000,
        at in 0_u64..1_500_000,
        sig in "[a-z0-9]{6,16}",
        receipt in prop::option::of("[a-f0-9]{8,16}"),
    ) {
        let mut collector = FanoutCollector::new(
            "origin".to_owned(),
            local_results.clone(),
            0,
            deadline,
        );
        collector
            .plan("peer-1", vec!["origin".to_owned(), "peer-1".to_owned()])
            .unwrap();
        collector
            .record_answer("peer-1", remote_results.clone(), sig.clone(), receipt.clone(), at)
            .unwrap();

        prop_assert_eq!(collector.planned_count(), 1);
        prop_assert_eq!(collector.recorded_count(), 1);
        prop_assert_eq!(collector.pending_count(), 0);

        let answer = collector.finish();
        prop_assert_eq!(answer.provenance.len(), 2);
        let hop = &answer.provenance[1];
        prop_assert_eq!(hop.hop_index, 1);
        prop_assert_eq!(&hop.peer_id, "peer-1");

        if at >= deadline {
            prop_assert_eq!(hop.status, HopStatus::Timeout);
            prop_assert_eq!(hop.generated_at, deadline);
            prop_assert!(hop.responder_signature.is_none());
            prop_assert!(hop.receipt_digest.is_none());
            prop_assert!(answer.is_partial());
            prop_assert_eq!(answer.unanswered_peers, vec!["peer-1".to_owned()]);
            prop_assert_eq!(answer.results, local_results);
        } else {
            let expected_status = if remote_results.is_empty() {
                HopStatus::Empty
            } else {
                HopStatus::Answered
            };
            prop_assert_eq!(hop.status, expected_status);
            prop_assert_eq!(hop.generated_at, at);
            prop_assert_eq!(hop.responder_signature.as_deref(), Some(sig.as_str()));
            prop_assert_eq!(&hop.receipt_digest, &receipt);
            prop_assert!(answer.is_complete());
            prop_assert!(answer.unanswered_peers.is_empty());
            let mut expected_results = local_results;
            expected_results.extend(remote_results);
            prop_assert_eq!(answer.results, expected_results);
        }
    }

    #[test]
    fn record_status_rejects_answer_variants_and_classifies_completeness(
        status in arb_hop_status(),
        at in any::<u64>(),
    ) {
        let mut collector = FanoutCollector::<u32>::new(
            "origin".to_owned(),
            Vec::new(),
            0,
            10_000,
        );
        collector.plan("peer-a", vec!["peer-a".to_owned()]).unwrap();

        let res = collector.record_status("peer-a", status, at);
        if status.is_answer() {
            prop_assert_eq!(res, Err(FanoutError::StatusNeedsResponse(status)));
            prop_assert_eq!(collector.recorded_count(), 0);
            prop_assert_eq!(collector.pending_count(), 1);
        } else {
            prop_assert_eq!(res, Ok(()));
            prop_assert_eq!(collector.recorded_count(), 1);
            let answer = collector.finish();
            if status.is_policy_exclusion() {
                prop_assert_eq!(answer.completeness, Some(Completeness::Complete));
                prop_assert!(answer.unanswered_peers.is_empty());
            } else {
                prop_assert_eq!(answer.completeness, Some(Completeness::Partial));
                prop_assert_eq!(answer.unanswered_peers, vec!["peer-a".to_owned()]);
            }
        }
    }

    #[test]
    fn collector_plan_order_errors_and_finish_vs_finish_at_limit(
        deadline in 10_u64..100_000,
        local_results in prop::collection::vec(any::<u32>(), 0..=3),
        actions in prop::collection::vec(arb_hop_action(50_000), 1..=8),
        at_limit in any::<bool>(),
    ) {
        let mut collector = FanoutCollector::new(
            "origin".to_owned(),
            local_results.clone(),
            5,
            deadline,
        );
        let peer_names: Vec<String> = (0..actions.len()).map(|i| format!("peer-{i}")).collect();

        for peer in &peer_names {
            collector.plan(peer, vec!["origin".to_owned(), peer.clone()]).unwrap();
            prop_assert_eq!(
                collector.plan(peer, vec![]),
                Err(FanoutError::DuplicatePeer(peer.clone()))
            );
        }

        prop_assert_eq!(
            collector.record_status("unplanned-peer", HopStatus::Unavailable, 1),
            Err(FanoutError::UnknownPeer("unplanned-peer".to_owned()))
        );

        let mut expected_recorded = 0_usize;
        for (peer, action) in peer_names.iter().zip(actions.iter()) {
            match action {
                HopAction::Answer {
                    results,
                    sig,
                    receipt,
                    at,
                } => {
                    collector
                        .record_answer(peer, results.clone(), sig.clone(), receipt.clone(), *at)
                        .unwrap();
                    expected_recorded += 1;
                    prop_assert_eq!(
                        collector.record_status(peer, HopStatus::Refused, *at),
                        Err(FanoutError::AlreadyRecorded(peer.clone()))
                    );
                }
                HopAction::Status { status, at } => {
                    collector.record_status(peer, *status, *at).unwrap();
                    expected_recorded += 1;
                    prop_assert_eq!(
                        collector.record_status(peer, HopStatus::Timeout, *at),
                        Err(FanoutError::AlreadyRecorded(peer.clone()))
                    );
                }
                HopAction::Unrecorded => {}
            }
        }

        prop_assert_eq!(collector.planned_count(), actions.len());
        prop_assert_eq!(collector.recorded_count(), expected_recorded);
        prop_assert_eq!(collector.pending_count(), actions.len() - expected_recorded);

        let answer = if at_limit {
            collector.finish_at_limit()
        } else {
            collector.finish()
        };

        let expected_hops = if at_limit {
            expected_recorded + 1
        } else {
            actions.len() + 1
        };
        prop_assert_eq!(answer.provenance.len(), expected_hops);
        for (idx, entry) in answer.provenance.iter().enumerate() {
            prop_assert_eq!(usize::try_from(entry.hop_index).unwrap(), idx);
        }

        let partial_hops: Vec<String> = answer
            .provenance
            .iter()
            .skip(1)
            .filter(|e| e.status.leaves_partial())
            .map(|e| e.peer_id.clone())
            .collect();
        prop_assert_eq!(&answer.unanswered_peers, &partial_hops);
        prop_assert_eq!(answer.unanswered_count(), partial_hops.len());
        prop_assert_eq!(answer.is_partial(), !partial_hops.is_empty());
        prop_assert_eq!(answer.is_complete(), partial_hops.is_empty());

        let json = serde_json::to_string(&answer).unwrap();
        let decoded: FanoutAnswer<u32> = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(decoded, answer);
    }
}

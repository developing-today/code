//! Property-based tests for `id_sync::fanout_answer` (Run 210 audit, Refs #11414).

#![forbid(unsafe_code)]

use id_sync::fanout_answer::{
    Completeness, FanoutAnswer, FanoutCollector, FanoutError, HopStatus, ProvenanceEntry,
};
use proptest::prelude::*;
use proptest::test_runner::TestCaseError;

const ALL_STATUSES: [HopStatus; 9] = [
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

const NON_ANSWER_STATUSES: [HopStatus; 7] = [
    HopStatus::NotPermitted,
    HopStatus::Ineligible,
    HopStatus::Timeout,
    HopStatus::Unavailable,
    HopStatus::Refused,
    HopStatus::BudgetExhausted,
    HopStatus::ResultEvicted,
];

#[derive(Clone, Debug)]
enum RemoteAction {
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

fn arb_hop_status() -> impl Strategy<Value = HopStatus> {
    prop::sample::select(&ALL_STATUSES[..])
}

fn arb_non_answer_status() -> impl Strategy<Value = HopStatus> {
    prop::sample::select(&NON_ANSWER_STATUSES[..])
}

fn arb_remote_action(deadline: u64) -> impl Strategy<Value = RemoteAction> {
    let near_deadline = prop_oneof![
        Just(0_u64),
        Just(deadline.saturating_sub(1)),
        Just(deadline),
        Just(deadline.saturating_add(1)),
        any::<u64>(),
    ];
    prop_oneof![
        (
            prop::collection::vec(any::<u32>(), 0..=4),
            "[a-z0-9]{4,12}",
            prop::option::of("[a-f0-9]{6,12}"),
            near_deadline.clone(),
        )
            .prop_map(|(results, sig, receipt, at)| RemoteAction::Answer {
                results,
                sig,
                receipt,
                at,
            }),
        (arb_non_answer_status(), near_deadline)
            .prop_map(|(status, at)| RemoteAction::Status { status, at }),
        Just(RemoteAction::Unrecorded),
    ]
}

proptest! {
    #[test]
    fn hop_status_predicates_partition_all_variants_and_roundtrip_json(status in arb_hop_status()) {
        let count = usize::from(status.is_answer())
            + usize::from(status.is_policy_exclusion())
            + usize::from(status.leaves_partial());
        prop_assert_eq!(count, 1);

        let Ok(json) = serde_json::to_string(&status) else {
            return Err(TestCaseError::fail("HopStatus serialization failed"));
        };
        let Ok(decoded) = serde_json::from_str::<HopStatus>(&json) else {
            return Err(TestCaseError::fail("HopStatus deserialization failed"));
        };
        prop_assert_eq!(decoded, status);
    }

    #[test]
    fn local_only_collector_preserves_v1_wire_format(
        local in prop::collection::vec(any::<u32>(), 0..=8),
        local_at in any::<u64>(),
        deadline in any::<u64>(),
    ) {
        let collector = FanoutCollector::new("local-peer".to_owned(), local.clone(), local_at, deadline);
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
        prop_assert!(answer.provenance.is_empty());
        prop_assert!(answer.unanswered_peers.is_empty());

        let Ok(val) = serde_json::to_value(&answer) else {
            return Err(TestCaseError::fail("local-only FanoutAnswer serialization failed"));
        };
        let Some(obj) = val.as_object() else {
            return Err(TestCaseError::fail("FanoutAnswer must serialize to a JSON object"));
        };
        prop_assert_eq!(obj.len(), 1);
        prop_assert!(obj.contains_key("results"));

        let Ok(decoded) = serde_json::from_value::<FanoutAnswer<u32>>(val) else {
            return Err(TestCaseError::fail("local-only FanoutAnswer deserialization failed"));
        };
        prop_assert_eq!(decoded, answer);
    }

    #[test]
    fn collector_error_contracts_hold(
        deadline in 1_u64..1_000_000_u64,
        at in any::<u64>(),
        answer_status in prop::sample::select(&[HopStatus::Answered, HopStatus::Empty][..]),
    ) {
        let mut collector: FanoutCollector<u32> =
            FanoutCollector::new("origin".to_owned(), vec![1], 0, deadline);

        prop_assert_eq!(
            collector.record_status("ghost", HopStatus::Unavailable, at),
            Err(FanoutError::UnknownPeer("ghost".to_owned()))
        );
        prop_assert_eq!(
            collector.record_answer("ghost", vec![2], "sig".to_owned(), None, at),
            Err(FanoutError::UnknownPeer("ghost".to_owned()))
        );

        prop_assert_eq!(collector.plan("peer-a", vec!["origin".to_owned(), "peer-a".to_owned()]), Ok(()));
        prop_assert_eq!(
            collector.plan("peer-a", vec!["origin".to_owned(), "peer-a".to_owned()]),
            Err(FanoutError::DuplicatePeer("peer-a".to_owned()))
        );
        prop_assert_eq!(
            collector.record_status("peer-a", answer_status, at),
            Err(FanoutError::StatusNeedsResponse(answer_status))
        );
        prop_assert_eq!(collector.planned_count(), 1);
        prop_assert_eq!(collector.recorded_count(), 0);
        prop_assert_eq!(collector.pending_count(), 1);

        prop_assert_eq!(
            collector.record_status("peer-a", HopStatus::Refused, at),
            Ok(())
        );
        prop_assert_eq!(collector.recorded_count(), 1);
        prop_assert_eq!(collector.pending_count(), 0);

        prop_assert_eq!(
            collector.record_status("peer-a", HopStatus::Timeout, at),
            Err(FanoutError::AlreadyRecorded("peer-a".to_owned()))
        );
        prop_assert_eq!(
            collector.record_answer("peer-a", vec![3], "sig".to_owned(), None, at),
            Err(FanoutError::AlreadyRecorded("peer-a".to_owned()))
        );
    }

    #[test]
    fn finish_enforces_deadline_completeness_hop_order_and_serde_roundtrip(
        local in prop::collection::vec(any::<u32>(), 0..=4),
        local_at in any::<u64>(),
        deadline in 0_u64..100_000_u64,
        actions in prop::collection::vec(arb_remote_action(50_000), 1..=8),
    ) {
        let mut collector = FanoutCollector::new("origin".to_owned(), local.clone(), local_at, deadline);
        let mut expected_results = local.clone();
        let mut expected_unanswered = Vec::new();
        let mut recorded_so_far = 0_usize;

        for (i, action) in actions.iter().enumerate() {
            let peer = format!("peer-{i}");
            let path = vec!["origin".to_owned(), peer.clone()];
            prop_assert_eq!(collector.plan(&peer, path), Ok(()));
            match action {
                RemoteAction::Answer {
                    results,
                    sig,
                    receipt,
                    at,
                } => {
                    prop_assert_eq!(
                        collector.record_answer(&peer, results.clone(), sig.clone(), receipt.clone(), *at),
                        Ok(())
                    );
                    recorded_so_far += 1;
                    if *at >= deadline {
                        expected_unanswered.push(peer);
                    } else {
                        expected_results.extend(results.iter().copied());
                    }
                }
                RemoteAction::Status { status, at } => {
                    prop_assert_eq!(collector.record_status(&peer, *status, *at), Ok(()));
                    recorded_so_far += 1;
                    if status.leaves_partial() {
                        expected_unanswered.push(peer);
                    }
                }
                RemoteAction::Unrecorded => {
                    expected_unanswered.push(peer);
                }
            }
            prop_assert_eq!(collector.planned_count(), i + 1);
            prop_assert_eq!(collector.recorded_count(), recorded_so_far);
            prop_assert_eq!(collector.pending_count(), (i + 1) - recorded_so_far);
        }

        let answer = collector.finish();
        prop_assert!(!answer.is_local_only());
        prop_assert_eq!(&answer.results, &expected_results);
        prop_assert_eq!(&answer.unanswered_peers, &expected_unanswered);
        prop_assert_eq!(answer.unanswered_count(), expected_unanswered.len());
        prop_assert_eq!(answer.provenance.len(), actions.len() + 1);

        if expected_unanswered.is_empty() {
            prop_assert_eq!(answer.completeness, Some(Completeness::Complete));
            prop_assert!(answer.is_complete());
            prop_assert!(!answer.is_partial());
        } else {
            prop_assert_eq!(answer.completeness, Some(Completeness::Partial));
            prop_assert!(answer.is_partial());
            prop_assert!(!answer.is_complete());
        }

        // Hop 0 is the local store; remote hops are strictly 1..=N in planned order.
        prop_assert_eq!(answer.provenance[0].hop_index, 0);
        prop_assert_eq!(&answer.provenance[0].peer_id, "origin");
        prop_assert_eq!(
            answer.provenance[0].status,
            if local.is_empty() { HopStatus::Empty } else { HopStatus::Answered }
        );
        for (idx, entry) in answer.provenance.iter().enumerate().skip(1) {
            prop_assert_eq!(usize::try_from(entry.hop_index), Ok(idx));
            let expected_peer = format!("peer-{}", idx - 1);
            prop_assert_eq!(&entry.peer_id, &expected_peer);
        }

        let Ok(json) = serde_json::to_string(&answer) else {
            return Err(TestCaseError::fail("FanoutAnswer serialization failed"));
        };
        let Ok(decoded) = serde_json::from_str::<FanoutAnswer<u32>>(&json) else {
            return Err(TestCaseError::fail("FanoutAnswer deserialization failed"));
        };
        prop_assert_eq!(decoded, answer);
    }

    #[test]
    fn finish_at_limit_omits_unasked_remotes_without_marking_partial(
        local in prop::collection::vec(any::<u32>(), 0..=3),
        recorded_count in 0_usize..=4_usize,
        unasked_count in 1_usize..=4_usize,
    ) {
        let deadline = 10_000_u64;
        let mut collector = FanoutCollector::new("origin".to_owned(), local, 100, deadline);
        let total = recorded_count + unasked_count;
        for i in 0..total {
            let peer = format!("p-{i}");
            prop_assert_eq!(collector.plan(&peer, vec!["origin".to_owned(), peer.clone()]), Ok(()));
            if i < recorded_count {
                prop_assert_eq!(
                    collector.record_answer(&peer, vec![42], format!("sig-{i}"), None, 500),
                    Ok(())
                );
            }
        }
        let answer = collector.finish_at_limit();
        prop_assert_eq!(answer.completeness, Some(Completeness::Complete));
        prop_assert!(answer.is_complete());
        prop_assert!(answer.unanswered_peers.is_empty());
        prop_assert_eq!(answer.provenance.len(), recorded_count + 1);
    }

    #[test]
    fn serde_rejects_unknown_fields_on_provenance_and_answer(
        hop_index in any::<u32>(),
        generated_at in any::<u64>(),
    ) {
        let bad_entry = serde_json::json!({
            "hop_index": hop_index,
            "peer_id": "peer-0",
            "path": ["origin", "peer-0"],
            "status": "answered",
            "generated_at": generated_at,
            "unexpected_extra": true
        });
        prop_assert!(serde_json::from_value::<ProvenanceEntry>(bad_entry).is_err());

        let bad_answer = serde_json::json!({
            "results": [1_u32, 2_u32],
            "unexpected_extra": "reject"
        });
        prop_assert!(serde_json::from_value::<FanoutAnswer<u32>>(bad_answer).is_err());
    }
}

//! Property-based tests for `id_sync::fanout_answer`.
//!
//! Covers `HopStatus` predicate partitioning, `FanoutCollector` planning and
//! recording invariants, deadline cutoff semantics, `finish` vs
//! `finish_at_limit` provenance/completeness rules, error paths, and JSON
//! round-trip serialization.

use id_sync::fanout_answer::{Completeness, FanoutAnswer, FanoutCollector, FanoutError, HopStatus};
use proptest::prelude::*;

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

fn arb_status() -> impl Strategy<Value = HopStatus> {
    (0..ALL_STATUSES.len()).prop_map(|idx| ALL_STATUSES[idx])
}

fn arb_non_answer_status() -> impl Strategy<Value = HopStatus> {
    (0..NON_ANSWER_STATUSES.len()).prop_map(|idx| NON_ANSWER_STATUSES[idx])
}

#[derive(Debug, Clone)]
enum RemoteAction {
    Answer {
        results: Vec<u32>,
        sig: String,
        digest: Option<String>,
        at: u64,
    },
    Status {
        status: HopStatus,
        at: u64,
    },
    Unrecorded,
}

fn arb_remote_action(deadline: u64) -> impl Strategy<Value = RemoteAction> {
    let at_strategy = prop_oneof![
        0..=deadline.saturating_sub(1),
        Just(deadline),
        deadline..=deadline.saturating_add(5_000),
    ];
    prop_oneof![
        (
            prop::collection::vec(any::<u32>(), 0..=4),
            "[a-z0-9]{4,12}",
            prop::option::of("[0-9a-f]{8,16}"),
            at_strategy.clone(),
        )
            .prop_map(|(results, sig, digest, at)| RemoteAction::Answer {
                results,
                sig,
                digest,
                at,
            }),
        (arb_non_answer_status(), at_strategy)
            .prop_map(|(status, at)| RemoteAction::Status { status, at }),
        Just(RemoteAction::Unrecorded),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn hop_status_predicates_partition_all_variants(status in arb_status()) {
        let flags = [
            status.is_answer(),
            status.is_policy_exclusion(),
            status.leaves_partial(),
        ];
        let true_count = flags.into_iter().filter(|flag| *flag).count();
        prop_assert_eq!(true_count, 1);

        let json = serde_json::to_string(&status).map_err(|err| TestCaseError::fail(err.to_string()))?;
        let roundtrip: HopStatus = serde_json::from_str(&json)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        prop_assert_eq!(roundtrip, status);
    }

    #[test]
    fn local_only_fanout_has_no_provenance_or_completeness(
        local_peer in "[a-z][a-z0-9-]{1,10}",
        local_results in prop::collection::vec(any::<u32>(), 0..=8),
        local_at in any::<u64>(),
        deadline in any::<u64>(),
        stop_at_limit in any::<bool>(),
    ) {
        let collector = FanoutCollector::new(local_peer, local_results.clone(), local_at, deadline);
        prop_assert_eq!(collector.deadline(), deadline);
        prop_assert_eq!(collector.planned_count(), 0);
        prop_assert_eq!(collector.recorded_count(), 0);
        prop_assert_eq!(collector.pending_count(), 0);

        let answer = if stop_at_limit {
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
        prop_assert_eq!(answer.results, local_results);
    }

    #[test]
    fn duplicate_unknown_and_answer_status_errors_preserve_collector_state(
        local_at in 0_u64..10_000,
        deadline in 10_000_u64..100_000,
        answer_status in prop_oneof![Just(HopStatus::Answered), Just(HopStatus::Empty)],
        non_answer in arb_non_answer_status(),
    ) {
        let mut collector: FanoutCollector<u32> =
            FanoutCollector::new("local".to_owned(), vec![1], local_at, deadline);

        prop_assert_eq!(collector.plan("peer-a", vec!["hop-1".to_owned()]), Ok(()));
        prop_assert_eq!(
            collector.plan("peer-a", vec![]),
            Err(FanoutError::DuplicatePeer("peer-a".to_owned()))
        );
        prop_assert_eq!(
            collector.record_status("unknown", non_answer, local_at),
            Err(FanoutError::UnknownPeer("unknown".to_owned()))
        );
        prop_assert_eq!(
            collector.record_answer("unknown", vec![2], "sig".to_owned(), None, local_at),
            Err(FanoutError::UnknownPeer("unknown".to_owned()))
        );
        prop_assert_eq!(
            collector.record_status("peer-a", answer_status, local_at),
            Err(FanoutError::StatusNeedsResponse(answer_status))
        );
        // Failed record_status must not consume the peer slot.
        prop_assert_eq!(collector.recorded_count(), 0);
        prop_assert_eq!(collector.pending_count(), 1);

        prop_assert_eq!(collector.record_status("peer-a", non_answer, local_at), Ok(()));
        prop_assert_eq!(collector.recorded_count(), 1);
        prop_assert_eq!(collector.pending_count(), 0);
        prop_assert_eq!(
            collector.record_status("peer-a", non_answer, local_at),
            Err(FanoutError::AlreadyRecorded("peer-a".to_owned()))
        );
        prop_assert_eq!(
            collector.record_answer("peer-a", vec![9], "sig".to_owned(), None, local_at),
            Err(FanoutError::AlreadyRecorded("peer-a".to_owned()))
        );
    }

    #[test]
    fn collector_finish_and_finish_at_limit_invariants(
        local_results in prop::collection::vec(any::<u32>(), 0..=4),
        local_at in 0_u64..1_000,
        deadline in 1_000_u64..20_000,
        stop_at_limit in any::<bool>(),
        actions in prop::collection::vec(arb_remote_action(10_000), 1..=6),
    ) {
        let mut collector = FanoutCollector::new(
            "origin".to_owned(),
            local_results.clone(),
            local_at,
            deadline,
        );

        let peer_names: Vec<String> = (0..actions.len()).map(|i| format!("peer-{i}")).collect();
        for (i, peer) in peer_names.iter().enumerate() {
            let path = vec![format!("relay-{i}")];
            prop_assert_eq!(collector.plan(peer, path), Ok(()));
        }
        prop_assert_eq!(collector.planned_count(), actions.len());

        let mut expected_results = local_results.clone();
        let mut expected_unanswered = Vec::new();
        let mut expected_recorded = 0_usize;
        let mut expected_prov_len = 1_usize; // local hop 0

        for (peer, action) in peer_names.iter().zip(actions.iter()) {
            match action {
                RemoteAction::Answer {
                    results,
                    sig,
                    digest,
                    at,
                } => {
                    prop_assert_eq!(
                        collector.record_answer(
                            peer,
                            results.clone(),
                            sig.clone(),
                            digest.clone(),
                            *at,
                        ),
                        Ok(())
                    );
                    expected_recorded += 1;
                    expected_prov_len += 1;
                    if *at >= deadline {
                        expected_unanswered.push(peer.clone());
                    } else {
                        expected_results.extend(results.iter().copied());
                    }
                }
                RemoteAction::Status { status, at } => {
                    prop_assert_eq!(collector.record_status(peer, *status, *at), Ok(()));
                    expected_recorded += 1;
                    expected_prov_len += 1;
                    if status.leaves_partial() {
                        expected_unanswered.push(peer.clone());
                    }
                }
                RemoteAction::Unrecorded => {
                    if !stop_at_limit {
                        expected_prov_len += 1;
                        expected_unanswered.push(peer.clone());
                    }
                }
            }
        }

        prop_assert_eq!(collector.recorded_count(), expected_recorded);
        prop_assert_eq!(collector.pending_count(), actions.len() - expected_recorded);

        let answer = if stop_at_limit {
            collector.finish_at_limit()
        } else {
            collector.finish()
        };

        prop_assert!(!answer.is_local_only());
        prop_assert_eq!(&answer.results, &expected_results);
        prop_assert_eq!(&answer.unanswered_peers, &expected_unanswered);
        prop_assert_eq!(answer.unanswered_count(), expected_unanswered.len());
        prop_assert_eq!(answer.provenance.len(), expected_prov_len);

        // Hop indices are strictly contiguous starting at 0 (local peer).
        for (idx, entry) in answer.provenance.iter().enumerate() {
            prop_assert_eq!(usize::try_from(entry.hop_index), Ok(idx));
        }
        prop_assert_eq!(&answer.provenance[0].peer_id, "origin");
        prop_assert!(answer.provenance[0].path.is_empty());
        prop_assert_eq!(answer.provenance[0].generated_at, local_at);
        prop_assert_eq!(
            answer.provenance[0].status,
            if local_results.is_empty() {
                HopStatus::Empty
            } else {
                HopStatus::Answered
            }
        );

        let expect_complete = expected_unanswered.is_empty();
        prop_assert_eq!(answer.is_complete(), expect_complete);
        prop_assert_eq!(answer.is_partial(), !expect_complete);
        prop_assert_eq!(
            answer.completeness,
            Some(if expect_complete {
                Completeness::Complete
            } else {
                Completeness::Partial
            })
        );

        // Full FanoutAnswer JSON serialization round-trip.
        let encoded = serde_json::to_string(&answer)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        let decoded: FanoutAnswer<u32> = serde_json::from_str(&encoded)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        prop_assert_eq!(decoded, answer);
    }

    #[test]
    fn late_answer_at_or_after_deadline_becomes_timeout_without_results(
        deadline in 1_u64..100_000,
        delta in 0_u64..10_000,
        results in prop::collection::vec(any::<u32>(), 1..=5),
    ) {
        let mut collector = FanoutCollector::new("local".to_owned(), Vec::new(), 0, deadline);
        prop_assert_eq!(collector.plan("slow-peer", vec!["direct".to_owned()]), Ok(()));
        let arrival = deadline.saturating_add(delta);
        prop_assert_eq!(
            collector.record_answer(
                "slow-peer",
                results,
                "sig-late".to_owned(),
                Some("digest-late".to_owned()),
                arrival,
            ),
            Ok(())
        );
        let answer = collector.finish();
        prop_assert!(answer.results.is_empty());
        prop_assert!(answer.is_partial());
        prop_assert_eq!(answer.unanswered_peers, vec!["slow-peer".to_owned()]);
        prop_assert_eq!(answer.provenance.len(), 2);
        let remote = &answer.provenance[1];
        prop_assert_eq!(remote.status, HopStatus::Timeout);
        prop_assert_eq!(&remote.responder_signature, &None);
        prop_assert_eq!(&remote.receipt_digest, &None);
        prop_assert_eq!(remote.generated_at, deadline);
    }
}

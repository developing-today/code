#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for `id_sync::fanout_answer`.
//!
//! Verifies `HopStatus` partition invariants, v1 local-only serde omission,
//! deadline cutoff and unrecorded timeout semantics, `finish` vs
//! `finish_at_limit` completeness/provenance invariants, and deterministic
//! `FanoutError` reporting.

use id_sync::fanout_answer::{
    Completeness, FanoutAnswer, FanoutCollector, FanoutError, HopStatus,
};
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

const NON_ANSWER_STATUSES: [HopStatus; 7] = [
    HopStatus::NotPermitted,
    HopStatus::Ineligible,
    HopStatus::Timeout,
    HopStatus::Unavailable,
    HopStatus::Refused,
    HopStatus::BudgetExhausted,
    HopStatus::ResultEvicted,
];

fn arb_hop_status() -> impl Strategy<Value = HopStatus> {
    prop::sample::select(ALL_HOP_STATUSES.to_vec())
}

fn arb_non_answer_status() -> impl Strategy<Value = HopStatus> {
    prop::sample::select(NON_ANSWER_STATUSES.to_vec())
}

#[derive(Clone, Debug)]
enum RemoteAction {
    Answer {
        results: Vec<String>,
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

fn arb_remote_action(deadline: u64) -> impl Strategy<Value = RemoteAction> {
    let min_at = deadline.saturating_sub(50);
    let max_at = deadline.saturating_add(50);
    prop_oneof![
        (
            prop::collection::vec("[a-z0-9]{1,8}", 0..=4),
            "[a-f0-9]{8,16}",
            prop::option::of("[a-f0-9]{8,16}"),
            min_at..=max_at,
        )
            .prop_map(|(results, sig, receipt, at)| RemoteAction::Answer {
                results,
                sig,
                receipt,
                at,
            }),
        (arb_non_answer_status(), min_at..=max_at)
            .prop_map(|(status, at)| RemoteAction::Status { status, at }),
        Just(RemoteAction::Unrecorded),
    ]
}

proptest! {
    #[test]
    fn hop_status_classification_forms_exact_partition(status in arb_hop_status()) {
        let flags = [
            status.is_answer(),
            status.is_policy_exclusion(),
            status.leaves_partial(),
        ];
        let count = flags.into_iter().filter(|flag| *flag).count();
        prop_assert_eq!(count, 1);

        let encoded = serde_json::to_string(&status).unwrap();
        let decoded: HopStatus = serde_json::from_str(&encoded).unwrap();
        prop_assert_eq!(decoded, status);
    }

    #[test]
    fn local_only_fanout_omits_v2_fields_and_roundtrips(
        local_peer in "[a-z0-9]{3,12}",
        local in prop::collection::vec("[a-z0-9]{1,10}", 0..=8),
        local_at in 0_u64..=10_000_000,
        deadline in 0_u64..=10_000_000,
        at_limit in any::<bool>(),
    ) {
        let collector = FanoutCollector::new(local_peer, local.clone(), local_at, deadline);
        let answer = if at_limit {
            collector.finish_at_limit()
        } else {
            collector.finish()
        };

        prop_assert_eq!(&answer.results, &local);
        prop_assert_eq!(answer.completeness, None);
        prop_assert!(answer.provenance.is_empty());
        prop_assert!(answer.unanswered_peers.is_empty());

        let json = serde_json::to_string(&answer).unwrap();
        prop_assert!(!json.contains("completeness"));
        prop_assert!(!json.contains("provenance"));
        prop_assert!(!json.contains("unanswered_peers"));

        let decoded: FanoutAnswer<String> = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(decoded, answer);
    }

    #[test]
    fn collector_completeness_provenance_and_result_ordering_invariants(
        local_peer in "[a-z]{3,8}",
        local in prop::collection::vec("[a-z0-9]{1,8}", 0..=4),
        local_at in 0_u64..=1_000_000,
        deadline in 100_u64..=1_000_000,
        at_limit in any::<bool>(),
        actions in prop::collection::vec(arb_remote_action(500_000), 1..=8),
    ) {
        let effective_deadline = 500_000_u64.max(deadline.min(500_000));
        let mut collector = FanoutCollector::new(
            local_peer.clone(),
            local.clone(),
            local_at,
            effective_deadline,
        );

        let mut planned = Vec::with_capacity(actions.len());
        for (idx, action) in actions.into_iter().enumerate() {
            let peer_id = format!("peer-{idx}");
            let path = vec![local_peer.clone(), peer_id.clone()];
            collector.plan(&peer_id, path.clone()).unwrap();
            match &action {
                RemoteAction::Answer {
                    results,
                    sig,
                    receipt,
                    at,
                } => {
                    collector
                        .record_answer(&peer_id, results.clone(), sig.clone(), receipt.clone(), *at)
                        .unwrap();
                }
                RemoteAction::Status { status, at } => {
                    collector.record_status(&peer_id, *status, *at).unwrap();
                }
                RemoteAction::Unrecorded => {}
            }
            planned.push((peer_id, path, action));
        }

        let answer = if at_limit {
            collector.finish_at_limit()
        } else {
            collector.finish()
        };

        // Hop 0 is always local.
        prop_assert!(!answer.provenance.is_empty());
        prop_assert_eq!(answer.provenance[0].hop_index, 0);
        prop_assert_eq!(&answer.provenance[0].peer_id, &local_peer);
        prop_assert_eq!(
            answer.provenance[0].status,
            if local.is_empty() {
                HopStatus::Empty
            } else {
                HopStatus::Answered
            }
        );
        prop_assert_eq!(answer.provenance[0].generated_at, local_at);

        // Build expected results, provenance count, and unanswered peers.
        let mut expected_results = local;
        let mut expected_unanswered = Vec::new();
        let mut expected_remote_entries = 0_usize;

        for (peer_id, path, action) in planned {
            let (status, kept_results, expected_at, expected_sig) = match action {
                RemoteAction::Answer {
                    results,
                    sig,
                    receipt: _,
                    at,
                } => {
                    if at >= effective_deadline {
                        (HopStatus::Timeout, Vec::new(), effective_deadline, None)
                    } else if results.is_empty() {
                        (HopStatus::Empty, Vec::new(), at, Some(sig))
                    } else {
                        (HopStatus::Answered, results, at, Some(sig))
                    }
                }
                RemoteAction::Status { status, at } => (status, Vec::new(), at, None),
                RemoteAction::Unrecorded => {
                    if at_limit {
                        continue;
                    }
                    (HopStatus::Timeout, Vec::new(), effective_deadline, None)
                }
            };

            expected_remote_entries += 1;
            let entry = &answer.provenance[expected_remote_entries];
            prop_assert_eq!(entry.hop_index, u32::try_from(expected_remote_entries).unwrap());
            prop_assert_eq!(&entry.peer_id, &peer_id);
            prop_assert_eq!(&entry.path, &path);
            prop_assert_eq!(entry.status, status);
            prop_assert_eq!(entry.generated_at, expected_at);
            prop_assert_eq!(&entry.responder_signature, &expected_sig);

            if status.leaves_partial() {
                expected_unanswered.push(peer_id);
            }
            expected_results.extend(kept_results);
        }

        prop_assert_eq!(answer.provenance.len(), expected_remote_entries + 1);
        prop_assert_eq!(&answer.results, &expected_results);
        prop_assert_eq!(&answer.unanswered_peers, &expected_unanswered);
        let expected_completeness = if expected_unanswered.is_empty() {
            Completeness::Complete
        } else {
            Completeness::Partial
        };
        prop_assert_eq!(answer.completeness, Some(expected_completeness));

        let json = serde_json::to_string(&answer).unwrap();
        let decoded: FanoutAnswer<String> = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(decoded, answer);
    }

    #[test]
    fn collector_error_paths_are_deterministic(
        peer in "[a-z]{3,10}",
        unknown_suffix in "[0-9]{1,4}",
        deadline in 10_u64..=10_000,
    ) {
        let unknown = format!("{peer}-missing-{unknown_suffix}");
        let mut collector = FanoutCollector::<String>::new("local".to_owned(), Vec::new(), 1, deadline);

        collector.plan(&peer, vec!["local".to_owned(), peer.clone()]).unwrap();
        prop_assert_eq!(
            collector.plan(&peer, Vec::new()),
            Err(FanoutError::DuplicatePeer(peer.clone()))
        );
        prop_assert_eq!(
            collector.record_status(&peer, HopStatus::Answered, 2),
            Err(FanoutError::StatusNeedsResponse(HopStatus::Answered))
        );
        prop_assert_eq!(
            collector.record_status(&peer, HopStatus::Empty, 2),
            Err(FanoutError::StatusNeedsResponse(HopStatus::Empty))
        );
        prop_assert_eq!(
            collector.record_status(&unknown, HopStatus::Unavailable, 2),
            Err(FanoutError::UnknownPeer(unknown.clone()))
        );
        prop_assert_eq!(
            collector.record_answer(&unknown, Vec::new(), "sig".to_owned(), None, 2),
            Err(FanoutError::UnknownPeer(unknown))
        );

        collector.record_status(&peer, HopStatus::Refused, 5).unwrap();
        prop_assert_eq!(
            collector.record_status(&peer, HopStatus::Unavailable, 6),
            Err(FanoutError::AlreadyRecorded(peer.clone()))
        );
        prop_assert_eq!(
            collector.record_answer(&peer, Vec::new(), "sig".to_owned(), None, 6),
            Err(FanoutError::AlreadyRecorded(peer))
        );
    }
}

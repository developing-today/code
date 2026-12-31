//! Integration property-based tests for [`id_sync::fanout_answer`].
//!
//! Audited source: `pkgs/id/crates/id-sync/src/fanout_answer.rs` (`Refs #11414`).
//! Run telemetry: model `Gemini` (generic runtime identifier),
//! UTC `2026-12-30T03:22:42Z`, local `2026-12-29T21:22:42-06:00`,
//! seed prefix `e4d82bbb24efc6b5` (Rank #1 of 9 unlocked non-recent modules).

use id_sync::fanout_answer::{
    Completeness, FanoutAnswer, FanoutCollector, FanoutError, HopStatus, ProvenanceEntry,
};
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

#[derive(Clone, Debug)]
enum RemoteOutcome {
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

fn hop_status_strategy() -> impl Strategy<Value = HopStatus> {
    (0_usize..ALL_STATUSES.len()).prop_map(|idx| ALL_STATUSES[idx])
}

fn non_answer_status_strategy() -> impl Strategy<Value = HopStatus> {
    (0_usize..NON_ANSWER_STATUSES.len()).prop_map(|idx| NON_ANSWER_STATUSES[idx])
}

fn remote_outcome_strategy(deadline: u64) -> impl Strategy<Value = RemoteOutcome> {
    let at_range = 0_u64..=deadline.saturating_add(500);
    prop_oneof![
        (
            prop::collection::vec(any::<u32>(), 0..4),
            "[a-z0-9-]{1,12}",
            prop::option::of("[a-z0-9-]{1,12}"),
            at_range.clone(),
        )
            .prop_map(|(results, sig, receipt, at)| RemoteOutcome::Answer {
                results,
                sig,
                receipt,
                at,
            }),
        (non_answer_status_strategy(), at_range)
            .prop_map(|(status, at)| RemoteOutcome::Status { status, at }),
        Just(RemoteOutcome::Unrecorded),
    ]
}

#[test]
fn hop_status_three_way_partition_is_exhaustive_and_disjoint() {
    for status in ALL_STATUSES {
        let count = usize::from(status.is_answer())
            + usize::from(status.is_policy_exclusion())
            + usize::from(status.leaves_partial());
        assert_eq!(
            count, 1,
            "status {status:?} must belong to exactly one partition"
        );
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 96, ..ProptestConfig::default() })]

    /// Every `HopStatus` and `Completeness` variant round-trips through JSON
    /// with snake_case tags, and unknown tags are rejected.
    #[test]
    fn status_and_completeness_json_roundtrip_and_reject_unknown(
        status in hop_status_strategy(),
        complete in any::<bool>(),
        bad_tag in "[a-z_]{1,24}".prop_filter("must not match known tags", |s| {
            !matches!(
                s.as_str(),
                "answered"
                    | "empty"
                    | "not_permitted"
                    | "ineligible"
                    | "timeout"
                    | "unavailable"
                    | "refused"
                    | "budget_exhausted"
                    | "result_evicted"
                    | "complete"
                    | "partial"
            )
        }),
    ) {
        let Ok(s_json) = serde_json::to_string(&status) else {
            return Err(TestCaseError::fail("HopStatus failed to serialize"));
        };
        let Ok(s_back) = serde_json::from_str::<HopStatus>(&s_json) else {
            return Err(TestCaseError::fail("HopStatus failed to deserialize"));
        };
        prop_assert_eq!(s_back, status);

        let comp = if complete {
            Completeness::Complete
        } else {
            Completeness::Partial
        };
        let Ok(c_json) = serde_json::to_string(&comp) else {
            return Err(TestCaseError::fail("Completeness failed to serialize"));
        };
        let Ok(c_back) = serde_json::from_str::<Completeness>(&c_json) else {
            return Err(TestCaseError::fail("Completeness failed to deserialize"));
        };
        prop_assert_eq!(c_back, comp);

        let quoted = format!("\"{bad_tag}\"");
        prop_assert!(serde_json::from_str::<HopStatus>(&quoted).is_err());
        prop_assert!(serde_json::from_str::<Completeness>(&quoted).is_err());
    }

    /// With zero planned remotes, both `finish()` and `finish_at_limit()` yield
    /// a v1 local-only answer whose serialized JSON contains only `"results"`.
    #[test]
    fn local_only_answer_matches_v1_wire_compatibility(
        local_results in prop::collection::vec(any::<u32>(), 0..16),
        local_at in any::<u64>(),
        deadline in any::<u64>(),
        at_limit in any::<bool>(),
    ) {
        let collector = FanoutCollector::new("local".to_owned(), local_results.clone(), local_at, deadline);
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
        prop_assert_eq!(answer.unanswered_count(), 0);
        prop_assert_eq!(&answer.results, &local_results);
        prop_assert!(answer.provenance.is_empty());

        let Ok(val) = serde_json::to_value(&answer) else {
            return Err(TestCaseError::fail("local-only FanoutAnswer failed to serialize"));
        };
        let Some(obj) = val.as_object() else {
            return Err(TestCaseError::fail("expected JSON object"));
        };
        prop_assert_eq!(obj.len(), 1);
        prop_assert!(obj.contains_key("results"));

        let Ok(round) = serde_json::from_value::<FanoutAnswer<u32>>(val) else {
            return Err(TestCaseError::fail("local-only FanoutAnswer failed to deserialize"));
        };
        prop_assert_eq!(round, answer);
    }

    /// Recording outcomes in arbitrary arrival order preserves planned hop
    /// order for results, provenance, and `unanswered_peers`, while keeping
    /// progress counters exact and enforcing the strict `at < deadline` cutoff.
    #[test]
    fn finish_preserves_plan_order_deadline_cutoff_and_completeness_invariant(
        local_results in prop::collection::vec(any::<u32>(), 0..6),
        local_at in 0_u64..1_000,
        deadline in 1_000_u64..5_000,
        outcomes in prop::collection::vec(remote_outcome_strategy(5_000), 1..12),
        reverse_arrival in any::<bool>(),
    ) {
        let mut collector = FanoutCollector::new("origin".to_owned(), local_results.clone(), local_at, deadline);
        let peer_names: Vec<String> = (0..outcomes.len()).map(|i| format!("peer-{i:02}")).collect();

        for name in &peer_names {
            let res = collector.plan(name, vec!["origin".to_owned(), name.clone()]);
            prop_assert_eq!(res, Ok(()));
        }
        prop_assert_eq!(collector.planned_count(), outcomes.len());
        prop_assert_eq!(collector.recorded_count(), 0);
        prop_assert_eq!(collector.pending_count(), outcomes.len());

        let indices: Vec<usize> = if reverse_arrival {
            (0..outcomes.len()).rev().collect()
        } else {
            (0..outcomes.len()).collect()
        };

        let mut recorded_so_far = 0_usize;
        for idx in indices {
            let name = &peer_names[idx];
            match &outcomes[idx] {
                RemoteOutcome::Answer { results, sig, receipt, at } => {
                    let res = collector.record_answer(name, results.clone(), sig.clone(), receipt.clone(), *at);
                    prop_assert_eq!(res, Ok(()));
                    recorded_so_far += 1;
                }
                RemoteOutcome::Status { status, at } => {
                    let res = collector.record_status(name, *status, *at);
                    prop_assert_eq!(res, Ok(()));
                    recorded_so_far += 1;
                }
                RemoteOutcome::Unrecorded => {}
            }
            prop_assert_eq!(collector.recorded_count(), recorded_so_far);
            prop_assert_eq!(collector.pending_count(), outcomes.len() - recorded_so_far);
        }

        let answer = collector.finish();
        prop_assert!(!answer.is_local_only());
        prop_assert_eq!(answer.provenance.len(), outcomes.len() + 1);
        prop_assert_eq!(answer.provenance[0].hop_index, 0);
        prop_assert_eq!(answer.provenance[0].peer_id.as_str(), "origin");
        prop_assert_eq!(
            answer.provenance[0].status,
            if local_results.is_empty() { HopStatus::Empty } else { HopStatus::Answered }
        );

        let mut expected_results = local_results;
        let mut expected_unanswered = Vec::new();
        for (i, (name, outcome)) in peer_names.iter().zip(outcomes.iter()).enumerate() {
            let entry = &answer.provenance[i + 1];
            prop_assert_eq!(entry.hop_index, u32::try_from(i + 1).unwrap_or(u32::MAX));
            prop_assert_eq!(&entry.peer_id, name);

            match outcome {
                RemoteOutcome::Answer { results, sig, receipt, at } => {
                    if *at >= deadline {
                        prop_assert_eq!(entry.status, HopStatus::Timeout);
                        prop_assert_eq!(entry.generated_at, deadline);
                        prop_assert!(entry.responder_signature.is_none());
                        prop_assert!(entry.receipt_digest.is_none());
                        expected_unanswered.push(name.clone());
                    } else {
                        let expected_status = if results.is_empty() {
                            HopStatus::Empty
                        } else {
                            HopStatus::Answered
                        };
                        prop_assert_eq!(entry.status, expected_status);
                        prop_assert_eq!(entry.generated_at, *at);
                        prop_assert_eq!(entry.responder_signature.as_deref(), Some(sig.as_str()));
                        prop_assert_eq!(&entry.receipt_digest, receipt);
                        expected_results.extend_from_slice(results);
                    }
                }
                RemoteOutcome::Status { status, at } => {
                    prop_assert_eq!(entry.status, *status);
                    prop_assert_eq!(entry.generated_at, *at);
                    prop_assert!(entry.responder_signature.is_none());
                    if status.leaves_partial() {
                        expected_unanswered.push(name.clone());
                    }
                }
                RemoteOutcome::Unrecorded => {
                    prop_assert_eq!(entry.status, HopStatus::Timeout);
                    prop_assert_eq!(entry.generated_at, deadline);
                    prop_assert!(entry.responder_signature.is_none());
                    expected_unanswered.push(name.clone());
                }
            }
        }

        prop_assert_eq!(&answer.results, &expected_results);
        prop_assert_eq!(&answer.unanswered_peers, &expected_unanswered);
        prop_assert_eq!(answer.unanswered_count(), expected_unanswered.len());
        if expected_unanswered.is_empty() {
            prop_assert!(answer.is_complete());
            prop_assert!(!answer.is_partial());
        } else {
            prop_assert!(answer.is_partial());
            prop_assert!(!answer.is_complete());
        }

        let Ok(bytes) = serde_json::to_vec(&answer) else {
            return Err(TestCaseError::fail("FanoutAnswer failed to serialize"));
        };
        let Ok(decoded) = serde_json::from_slice::<FanoutAnswer<u32>>(&bytes) else {
            return Err(TestCaseError::fail("FanoutAnswer failed to deserialize"));
        };
        prop_assert_eq!(decoded, answer);
    }

    /// `finish_at_limit()` omits unrecorded remotes from provenance and
    /// `unanswered_peers`, renumbering kept hops densely from `1..=recorded`,
    /// while still marking the answer partial if any recorded hop left it partial.
    #[test]
    fn finish_at_limit_omits_unasked_remotes_and_renumbers_kept_hops(
        outcomes in prop::collection::vec(remote_outcome_strategy(5_000), 1..10),
    ) {
        let deadline = 3_000_u64;
        let mut collector = FanoutCollector::new("origin".to_owned(), vec![42_u32], 1, deadline);
        let peer_names: Vec<String> = (0..outcomes.len()).map(|i| format!("p{i}")).collect();
        for name in &peer_names {
            let _ = collector.plan(name, vec!["origin".to_owned(), name.clone()]);
        }

        let mut kept_peers = Vec::new();
        for (name, outcome) in peer_names.iter().zip(outcomes.iter()) {
            match outcome {
                RemoteOutcome::Answer { results, sig, receipt, at } => {
                    let _ = collector.record_answer(name, results.clone(), sig.clone(), receipt.clone(), *at);
                    kept_peers.push(name.clone());
                }
                RemoteOutcome::Status { status, at } => {
                    let _ = collector.record_status(name, *status, *at);
                    kept_peers.push(name.clone());
                }
                RemoteOutcome::Unrecorded => {}
            }
        }

        let answer = collector.finish_at_limit();
        prop_assert!(!answer.is_local_only());
        prop_assert_eq!(answer.provenance.len(), kept_peers.len() + 1);
        for (idx, expected_peer) in kept_peers.iter().enumerate() {
            let entry = &answer.provenance[idx + 1];
            prop_assert_eq!(entry.hop_index, u32::try_from(idx + 1).unwrap_or(u32::MAX));
            prop_assert_eq!(&entry.peer_id, expected_peer);
        }

        let expected_partial = answer.provenance[1..]
            .iter()
            .any(|e| e.status.leaves_partial());
        prop_assert_eq!(answer.is_partial(), expected_partial);
        prop_assert_eq!(answer.is_complete(), !expected_partial);
    }

    /// Policy exclusions (`Ineligible` and `NotPermitted`) appear in provenance
    /// without making the answer partial or appearing in `unanswered_peers`.
    #[test]
    fn policy_exclusions_never_degrade_completeness(
        flags in prop::collection::vec(any::<bool>(), 1..12),
    ) {
        let mut collector = FanoutCollector::new("me".to_owned(), Vec::<u32>::new(), 0, 10_000);
        for (i, is_ineligible) in flags.iter().enumerate() {
            let name = format!("excl-{i}");
            let _ = collector.plan(&name, vec!["me".to_owned(), name.clone()]);
            let status = if *is_ineligible {
                HopStatus::Ineligible
            } else {
                HopStatus::NotPermitted
            };
            let _ = collector.record_status(&name, status, i as u64);
        }

        let answer = collector.finish();
        prop_assert!(answer.is_complete());
        prop_assert!(!answer.is_partial());
        prop_assert!(answer.unanswered_peers.is_empty());
        prop_assert_eq!(answer.provenance.len(), flags.len() + 1);
    }

    /// Misuse error paths (`DuplicatePeer`, `UnknownPeer`, `AlreadyRecorded`,
    /// `StatusNeedsResponse`) are enforced deterministically without corrupting
    /// collector counters.
    #[test]
    fn collector_misuse_returns_exact_errors_without_corrupting_state(
        peer in "[a-z]{1,10}",
        other in "[0-9]{1,10}",
        answer_status in prop_oneof![Just(HopStatus::Answered), Just(HopStatus::Empty)],
        non_answer in non_answer_status_strategy(),
    ) {
        let mut collector = FanoutCollector::new("me".to_owned(), Vec::<u32>::new(), 0, 5_000);
        prop_assert_eq!(collector.plan(&peer, vec!["me".to_owned(), peer.clone()]), Ok(()));
        prop_assert_eq!(
            collector.plan(&peer, Vec::new()),
            Err(FanoutError::DuplicatePeer(peer.clone()))
        );
        prop_assert_eq!(
            collector.record_status(&other, non_answer, 10),
            Err(FanoutError::UnknownPeer(other.clone()))
        );
        prop_assert_eq!(
            collector.record_answer(&other, vec![1], "sig".to_owned(), None, 10),
            Err(FanoutError::UnknownPeer(other))
        );
        prop_assert_eq!(
            collector.record_status(&peer, answer_status, 10),
            Err(FanoutError::StatusNeedsResponse(answer_status))
        );
        prop_assert_eq!(collector.recorded_count(), 0);
        prop_assert_eq!(collector.pending_count(), 1);

        prop_assert_eq!(collector.record_status(&peer, non_answer, 10), Ok(()));
        prop_assert_eq!(collector.recorded_count(), 1);
        prop_assert_eq!(collector.pending_count(), 0);

        prop_assert_eq!(
            collector.record_status(&peer, non_answer, 11),
            Err(FanoutError::AlreadyRecorded(peer.clone()))
        );
        prop_assert_eq!(
            collector.record_answer(&peer, vec![1], "sig".to_owned(), None, 11),
            Err(FanoutError::AlreadyRecorded(peer))
        );
    }

    /// `ProvenanceEntry` and `FanoutAnswer` reject unknown JSON fields under
    /// `#[serde(deny_unknown_fields)]`.
    #[test]
    fn provenance_and_answer_reject_injected_unknown_json_fields(
        extra_key in "[a-z_]{3,16}".prop_filter("not a real field", |k| {
            !matches!(
                k.as_str(),
                "hop_index"
                    | "peer_id"
                    | "path"
                    | "status"
                    | "responder_signature"
                    | "receipt_digest"
                    | "generated_at"
                    | "results"
                    | "completeness"
                    | "provenance"
                    | "unanswered_peers"
            )
        }),
        status in hop_status_strategy(),
        generated_at in any::<u64>(),
    ) {
        let entry = ProvenanceEntry {
            hop_index: 1,
            peer_id: "peer-x".to_owned(),
            path: vec!["origin".to_owned(), "peer-x".to_owned()],
            status,
            responder_signature: None,
            receipt_digest: None,
            generated_at,
        };
        let Ok(mut entry_val) = serde_json::to_value(&entry) else {
            return Err(TestCaseError::fail("ProvenanceEntry failed to serialize"));
        };
        if let Some(obj) = entry_val.as_object_mut() {
            obj.insert(extra_key.clone(), serde_json::json!(true));
        }
        prop_assert!(serde_json::from_value::<ProvenanceEntry>(entry_val).is_err());

        let answer: FanoutAnswer<u32> = FanoutAnswer {
            results: vec![7],
            completeness: Some(Completeness::Complete),
            provenance: vec![entry],
            unanswered_peers: Vec::new(),
        };
        let Ok(mut ans_val) = serde_json::to_value(&answer) else {
            return Err(TestCaseError::fail("FanoutAnswer failed to serialize"));
        };
        if let Some(obj) = ans_val.as_object_mut() {
            obj.insert(extra_key, serde_json::json!("injected"));
        }
        prop_assert!(serde_json::from_value::<FanoutAnswer<u32>>(ans_val).is_err());
    }
}

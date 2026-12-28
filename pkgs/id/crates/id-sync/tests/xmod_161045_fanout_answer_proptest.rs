//! Property-based tests for `id_sync::fanout_answer` (federated query fan-out
//! completeness, provenance, deadline cutoff, and v1 JSON compatibility).
//!
//! Refs #11414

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
enum PeerAction {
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
    LeavePending,
}

fn arb_peer_action() -> impl Strategy<Value = PeerAction> {
    prop_oneof![
        (
            prop::collection::vec("[a-z0-9]{1,8}", 0..=3),
            "[a-z0-9_-]{1,12}",
            prop::option::of("[a-z0-9_-]{1,12}"),
            0u64..=10_000,
        )
            .prop_map(|(results, sig, receipt, at)| PeerAction::Answer {
                results,
                sig,
                receipt,
                at,
            }),
        (arb_non_answer_status(), 0u64..=10_000)
            .prop_map(|(status, at)| PeerAction::Status { status, at }),
        Just(PeerAction::LeavePending),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn hop_status_predicates_partition_all_variants(status in arb_hop_status()) {
        let flags = [
            status.is_answer(),
            status.is_policy_exclusion(),
            status.leaves_partial(),
        ];
        let active_count = flags.iter().filter(|&&flag| flag).count();
        prop_assert_eq!(active_count, 1);

        let Ok(encoded) = serde_json::to_string(&status) else {
            return Err(TestCaseError::fail("HopStatus serialization failed"));
        };
        let Ok(decoded) = serde_json::from_str::<HopStatus>(&encoded) else {
            return Err(TestCaseError::fail("HopStatus deserialization failed"));
        };
        prop_assert_eq!(decoded, status);
    }

    #[test]
    fn v1_local_only_answer_omits_fanout_fields_and_roundtrips(
        local_results in prop::collection::vec("[a-z0-9]{1,8}", 0..=8),
        local_at in any::<u64>(),
        deadline in any::<u64>(),
        use_at_limit in any::<bool>(),
    ) {
        let collector = FanoutCollector::new(
            "origin".to_owned(),
            local_results.clone(),
            local_at,
            deadline,
        );
        prop_assert_eq!(collector.deadline(), deadline);
        prop_assert_eq!(collector.planned_count(), 0);
        prop_assert_eq!(collector.recorded_count(), 0);
        prop_assert_eq!(collector.pending_count(), 0);

        let answer = if use_at_limit {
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
        prop_assert!(answer.unanswered_peers.is_empty());

        let Ok(val) = serde_json::to_value(&answer) else {
            return Err(TestCaseError::fail("v1 FanoutAnswer to_value failed"));
        };
        let Some(obj) = val.as_object() else {
            return Err(TestCaseError::fail("serialized FanoutAnswer must be JSON object"));
        };
        prop_assert_eq!(obj.len(), 1);
        prop_assert!(obj.contains_key("results"));

        let Ok(roundtrip) = serde_json::from_value::<FanoutAnswer<String>>(val) else {
            return Err(TestCaseError::fail("v1 FanoutAnswer roundtrip failed"));
        };
        prop_assert_eq!(roundtrip, answer);
    }

    #[test]
    fn collector_error_paths_preserve_counts(
        peer_count in 1usize..=8,
        at in any::<u64>(),
    ) {
        let mut collector: FanoutCollector<String> =
            FanoutCollector::new("origin".to_owned(), Vec::new(), 0, 5_000);

        for i in 0..peer_count {
            let pid = format!("peer-{i}");
            let first = collector.plan(&pid, vec!["origin".to_owned(), pid.clone()]);
            prop_assert_eq!(first, Ok(()));
            let dup = collector.plan(&pid, vec!["origin".to_owned(), pid.clone()]);
            prop_assert_eq!(dup, Err(FanoutError::DuplicatePeer(pid.clone())));
            prop_assert_eq!(collector.planned_count(), i + 1);
            prop_assert_eq!(collector.recorded_count(), 0);
            prop_assert_eq!(collector.pending_count(), i + 1);
        }

        // Unknown peer rejected by both record_status and record_answer.
        prop_assert_eq!(
            collector.record_status("ghost", HopStatus::Unavailable, at),
            Err(FanoutError::UnknownPeer("ghost".to_owned()))
        );
        prop_assert_eq!(
            collector.record_answer("ghost", Vec::new(), "sig".to_owned(), None, at),
            Err(FanoutError::UnknownPeer("ghost".to_owned()))
        );

        // Answer statuses rejected by record_status.
        prop_assert_eq!(
            collector.record_status("peer-0", HopStatus::Answered, at),
            Err(FanoutError::StatusNeedsResponse(HopStatus::Answered))
        );
        prop_assert_eq!(
            collector.record_status("peer-0", HopStatus::Empty, at),
            Err(FanoutError::StatusNeedsResponse(HopStatus::Empty))
        );
        prop_assert_eq!(collector.recorded_count(), 0);
        prop_assert_eq!(collector.pending_count(), peer_count);

        // Recording once succeeds; recording a second time fails with AlreadyRecorded.
        prop_assert_eq!(
            collector.record_status("peer-0", HopStatus::Refused, at),
            Ok(())
        );
        prop_assert_eq!(collector.recorded_count(), 1);
        prop_assert_eq!(collector.pending_count(), peer_count - 1);
        prop_assert_eq!(
            collector.record_status("peer-0", HopStatus::Timeout, at),
            Err(FanoutError::AlreadyRecorded("peer-0".to_owned()))
        );
        prop_assert_eq!(
            collector.record_answer("peer-0", vec!["x".to_owned()], "sig".to_owned(), None, at),
            Err(FanoutError::AlreadyRecorded("peer-0".to_owned()))
        );
        prop_assert_eq!(
            collector.planned_count(),
            collector.recorded_count() + collector.pending_count()
        );
    }

    #[test]
    fn record_answer_enforces_strict_deadline_cutoff(
        results in prop::collection::vec("[a-z0-9]{1,8}", 0..=4),
        at in any::<u64>(),
        deadline in any::<u64>(),
    ) {
        let mut collector = FanoutCollector::new("origin".to_owned(), Vec::new(), 0, deadline);
        prop_assert_eq!(
            collector.plan("remote", vec!["origin".to_owned(), "remote".to_owned()]),
            Ok(())
        );
        prop_assert_eq!(
            collector.record_answer(
                "remote",
                results.clone(),
                "sig-r".to_owned(),
                Some("rcpt-r".to_owned()),
                at,
            ),
            Ok(())
        );
        let answer = collector.finish();
        prop_assert_eq!(answer.provenance.len(), 2);
        let hop = &answer.provenance[1];
        prop_assert_eq!(hop.hop_index, 1);

        if at >= deadline {
            prop_assert_eq!(hop.status, HopStatus::Timeout);
            prop_assert_eq!(hop.generated_at, deadline);
            prop_assert_eq!(&hop.responder_signature, &None);
            prop_assert_eq!(&hop.receipt_digest, &None);
            prop_assert!(answer.results.is_empty());
            prop_assert!(answer.is_partial());
            prop_assert_eq!(answer.unanswered_peers, vec!["remote".to_owned()]);
        } else {
            let expected_status = if results.is_empty() {
                HopStatus::Empty
            } else {
                HopStatus::Answered
            };
            prop_assert_eq!(hop.status, expected_status);
            prop_assert_eq!(hop.generated_at, at);
            prop_assert_eq!(hop.responder_signature.as_deref(), Some("sig-r"));
            prop_assert_eq!(hop.receipt_digest.as_deref(), Some("rcpt-r"));
            prop_assert_eq!(&answer.results, &results);
            prop_assert!(answer.is_complete());
            prop_assert!(answer.unanswered_peers.is_empty());
        }
    }

    #[test]
    fn finish_preserves_order_and_computes_exact_completeness(
        local_results in prop::collection::vec("[a-z]{1,6}", 0..=4),
        actions in prop::collection::vec(arb_peer_action(), 1..=10),
        deadline in 0u64..=10_000,
    ) {
        let mut collector =
            FanoutCollector::new("origin".to_owned(), local_results.clone(), 42, deadline);
        let mut expected_results = local_results;
        let mut expected_unanswered = Vec::new();

        for (idx, action) in actions.iter().enumerate() {
            let pid = format!("p{idx}");
            prop_assert_eq!(
                collector.plan(&pid, vec!["origin".to_owned(), pid.clone()]),
                Ok(())
            );
            match action {
                PeerAction::Answer {
                    results,
                    sig,
                    receipt,
                    at,
                } => {
                    prop_assert_eq!(
                        collector.record_answer(
                            &pid,
                            results.clone(),
                            sig.clone(),
                            receipt.clone(),
                            *at,
                        ),
                        Ok(())
                    );
                    if *at >= deadline {
                        expected_unanswered.push(pid);
                    } else {
                        expected_results.extend(results.iter().cloned());
                    }
                }
                PeerAction::Status { status, at } => {
                    prop_assert_eq!(collector.record_status(&pid, *status, *at), Ok(()));
                    if status.leaves_partial() {
                        expected_unanswered.push(pid);
                    }
                }
                PeerAction::LeavePending => {
                    expected_unanswered.push(pid);
                }
            }
        }

        let answer = collector.finish();
        prop_assert!(!answer.is_local_only());
        prop_assert_eq!(answer.provenance.len(), actions.len() + 1);
        for (idx, entry) in answer.provenance.iter().enumerate() {
            prop_assert_eq!(entry.hop_index as usize, idx);
        }
        prop_assert_eq!(&answer.results, &expected_results);
        prop_assert_eq!(&answer.unanswered_peers, &expected_unanswered);
        let expected_completeness = if answer.unanswered_count() == 0 {
            Completeness::Complete
        } else {
            Completeness::Partial
        };
        prop_assert_eq!(answer.completeness, Some(expected_completeness));
    }

    #[test]
    fn finish_at_limit_omits_pending_peers_with_contiguous_hops(
        actions in prop::collection::vec(arb_peer_action(), 1..=10),
        deadline in 0u64..=10_000,
    ) {
        let mut collector = FanoutCollector::new("origin".to_owned(), vec!["l".to_owned()], 1, deadline);
        let mut recorded_peers = 0usize;
        let mut expected_unanswered = Vec::new();

        for (idx, action) in actions.iter().enumerate() {
            let pid = format!("p{idx}");
            prop_assert_eq!(
                collector.plan(&pid, vec!["origin".to_owned(), pid.clone()]),
                Ok(())
            );
            match action {
                PeerAction::Answer {
                    results,
                    sig,
                    receipt,
                    at,
                } => {
                    recorded_peers += 1;
                    prop_assert_eq!(
                        collector.record_answer(
                            &pid,
                            results.clone(),
                            sig.clone(),
                            receipt.clone(),
                            *at,
                        ),
                        Ok(())
                    );
                    if *at >= deadline {
                        expected_unanswered.push(pid);
                    }
                }
                PeerAction::Status { status, at } => {
                    recorded_peers += 1;
                    prop_assert_eq!(collector.record_status(&pid, *status, *at), Ok(()));
                    if status.leaves_partial() {
                        expected_unanswered.push(pid);
                    }
                }
                PeerAction::LeavePending => {}
            }
        }

        let answer = collector.finish_at_limit();
        prop_assert_eq!(answer.provenance.len(), recorded_peers + 1);
        for (idx, entry) in answer.provenance.iter().enumerate() {
            prop_assert_eq!(entry.hop_index as usize, idx);
        }
        prop_assert_eq!(&answer.unanswered_peers, &expected_unanswered);
        prop_assert_eq!(answer.is_complete(), answer.unanswered_count() == 0);
        prop_assert_eq!(answer.is_partial(), answer.unanswered_count() > 0);
    }

    #[test]
    fn fanout_answer_json_roundtrip_and_deny_unknown_fields(
        local_results in prop::collection::vec("[a-z]{1,6}", 0..=3),
        actions in prop::collection::vec(arb_peer_action(), 1..=5),
        deadline in 0u64..=10_000,
    ) {
        let mut collector = FanoutCollector::new("origin".to_owned(), local_results, 10, deadline);
        for (idx, action) in actions.iter().enumerate() {
            let pid = format!("p{idx}");
            prop_assert_eq!(
                collector.plan(&pid, vec!["origin".to_owned(), pid.clone()]),
                Ok(())
            );
            match action {
                PeerAction::Answer {
                    results,
                    sig,
                    receipt,
                    at,
                } => {
                    prop_assert_eq!(
                        collector.record_answer(
                            &pid,
                            results.clone(),
                            sig.clone(),
                            receipt.clone(),
                            *at,
                        ),
                        Ok(())
                    );
                }
                PeerAction::Status { status, at } => {
                    prop_assert_eq!(collector.record_status(&pid, *status, *at), Ok(()));
                }
                PeerAction::LeavePending => {}
            }
        }

        let answer = collector.finish();
        let Ok(json_str) = serde_json::to_string(&answer) else {
            return Err(TestCaseError::fail("FanoutAnswer serialization failed"));
        };
        let Ok(roundtrip) = serde_json::from_str::<FanoutAnswer<String>>(&json_str) else {
            return Err(TestCaseError::fail("FanoutAnswer deserialization failed"));
        };
        prop_assert_eq!(&roundtrip, &answer);

        // Injecting an unknown top-level field must fail due to deny_unknown_fields.
        let Ok(mut val) = serde_json::to_value(&answer) else {
            return Err(TestCaseError::fail("to_value failed"));
        };
        if let Some(obj) = val.as_object_mut() {
            obj.insert("unexpected_extra".to_owned(), serde_json::json!(true));
        }
        prop_assert!(serde_json::from_value::<FanoutAnswer<String>>(val).is_err());
    }
}

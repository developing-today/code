//! Property-based tests for federated query fan-out answers (`fanout_answer.rs`).
//!
//! Verifies the `HopStatus` three-way partition (`is_answer`,
//! `is_policy_exclusion`, `leaves_partial`), v1 local-only JSON omission,
//! deadline cutoff (`at >= deadline` -> `Timeout`), error paths
//! (`DuplicatePeer`, `UnknownPeer`, `AlreadyRecorded`, `StatusNeedsResponse`),
//! `finish` vs. `finish_at_limit` completeness/provenance invariants, and
//! `FanoutAnswer` serde JSON round-trips.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_sync::fanout_answer::{Completeness, FanoutAnswer, FanoutCollector, FanoutError, HopStatus};
use proptest::prelude::*;

fn hop_status_strategy() -> impl Strategy<Value = HopStatus> {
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

fn non_answer_status_strategy() -> impl Strategy<Value = HopStatus> {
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
    fn hop_status_forms_exact_three_way_partition(status in hop_status_strategy()) {
        let count = usize::from(status.is_answer())
            + usize::from(status.is_policy_exclusion())
            + usize::from(status.leaves_partial());
        prop_assert_eq!(count, 1);

        // Serde JSON round-trip preserves every HopStatus variant.
        let json = serde_json::to_string(&status).unwrap();
        let decoded: HopStatus = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(decoded, status);
    }

    #[test]
    fn local_only_answer_omits_fanout_fields_in_json(
        local_results in prop::collection::vec("[a-z0-9]{1,8}", 0..=5),
        local_at in any::<u64>(),
        deadline in any::<u64>(),
    ) {
        let collector = FanoutCollector::new("local".to_string(), local_results.clone(), local_at, deadline);
        let answer = collector.finish();
        prop_assert_eq!(&answer.results, &local_results);
        prop_assert_eq!(answer.completeness, None);
        prop_assert!(answer.provenance.is_empty());
        prop_assert!(answer.unanswered_peers.is_empty());

        let val = serde_json::to_value(&answer).unwrap();
        let obj = val.as_object().unwrap();
        prop_assert!(obj.contains_key("results"));
        prop_assert!(!obj.contains_key("completeness"));
        prop_assert!(!obj.contains_key("provenance"));
        prop_assert!(!obj.contains_key("unanswered_peers"));

        let decoded: FanoutAnswer<String> = serde_json::from_value(val).unwrap();
        prop_assert_eq!(decoded, answer);
    }

    #[test]
    fn deadline_cutoff_and_collector_error_paths(
        deadline in 10u64..10_000,
        at in 0u64..20_000,
        results in prop::collection::vec("[a-z]{1,6}", 0..=4),
    ) {
        let mut collector = FanoutCollector::new("local".to_string(), vec!["loc".to_string()], 1, deadline);
        collector.plan("peer-1", vec!["local".to_string(), "peer-1".to_string()]).unwrap();
        prop_assert_eq!(
            collector.plan("peer-1", vec![]),
            Err(FanoutError::DuplicatePeer("peer-1".to_string()))
        );
        prop_assert_eq!(
            collector.record_status("peer-1", HopStatus::Answered, 1),
            Err(FanoutError::StatusNeedsResponse(HopStatus::Answered))
        );
        prop_assert_eq!(
            collector.record_status("peer-1", HopStatus::Empty, 1),
            Err(FanoutError::StatusNeedsResponse(HopStatus::Empty))
        );
        prop_assert_eq!(
            collector.record_status("unknown", HopStatus::Timeout, 1),
            Err(FanoutError::UnknownPeer("unknown".to_string()))
        );

        collector
            .record_answer("peer-1", results.clone(), "sig-1".to_string(), None, at)
            .unwrap();
        prop_assert_eq!(
            collector.record_status("peer-1", HopStatus::Refused, 1),
            Err(FanoutError::AlreadyRecorded("peer-1".to_string()))
        );

        let answer = collector.finish();
        prop_assert_eq!(answer.provenance.len(), 2);
        let hop1 = &answer.provenance[1];
        if at >= deadline {
            prop_assert_eq!(hop1.status, HopStatus::Timeout);
            prop_assert_eq!(hop1.generated_at, deadline);
            prop_assert_eq!(hop1.responder_signature.as_deref(), None);
            prop_assert_eq!(answer.completeness, Some(Completeness::Partial));
            prop_assert_eq!(answer.unanswered_peers, vec!["peer-1".to_string()]);
            prop_assert_eq!(answer.results, vec!["loc".to_string()]);
        } else {
            let expected_status = if results.is_empty() {
                HopStatus::Empty
            } else {
                HopStatus::Answered
            };
            prop_assert_eq!(hop1.status, expected_status);
            prop_assert_eq!(hop1.generated_at, at);
            prop_assert_eq!(hop1.responder_signature.as_deref(), Some("sig-1"));
            prop_assert_eq!(answer.completeness, Some(Completeness::Complete));
            prop_assert!(answer.unanswered_peers.is_empty());
            prop_assert_eq!(answer.results.len(), 1 + results.len());
        }
    }

    #[test]
    fn finish_vs_finish_at_limit_completeness_and_json_round_trip(
        outcomes in prop::collection::vec(prop::option::of(non_answer_status_strategy()), 1..=6),
        at_limit in any::<bool>(),
    ) {
        let deadline = 1_000u64;
        let mut collector = FanoutCollector::new("local".to_string(), Vec::<String>::new(), 0, deadline);
        let mut expected_unanswered = Vec::new();
        let mut expected_hops = 1usize; // local hop 0

        for (i, outcome) in outcomes.iter().enumerate() {
            let peer = format!("peer-{i}");
            collector.plan(&peer, vec!["local".to_string(), peer.clone()]).unwrap();
            match outcome {
                Some(status) => {
                    collector.record_status(&peer, *status, 500).unwrap();
                    expected_hops += 1;
                    if status.leaves_partial() {
                        expected_unanswered.push(peer);
                    }
                }
                None => {
                    if !at_limit {
                        expected_hops += 1;
                        expected_unanswered.push(peer);
                    }
                }
            }
        }

        let answer = if at_limit {
            collector.finish_at_limit()
        } else {
            collector.finish()
        };

        prop_assert_eq!(answer.provenance.len(), expected_hops);
        prop_assert_eq!(&answer.unanswered_peers, &expected_unanswered);
        let expected_completeness = if expected_unanswered.is_empty() {
            Completeness::Complete
        } else {
            Completeness::Partial
        };
        prop_assert_eq!(answer.completeness, Some(expected_completeness));

        // Contiguous hop_index 0..expected_hops.
        for (idx, entry) in answer.provenance.iter().enumerate() {
            prop_assert_eq!(entry.hop_index, u32::try_from(idx).unwrap());
        }

        // Full JSON round-trip preserves exact structure.
        let json = serde_json::to_vec(&answer).unwrap();
        let decoded: FanoutAnswer<String> = serde_json::from_slice(&json).unwrap();
        prop_assert_eq!(decoded, answer);
    }
}

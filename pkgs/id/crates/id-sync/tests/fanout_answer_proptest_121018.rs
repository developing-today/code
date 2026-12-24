//! Property-based tests for `id_sync::fanout_answer` covering `HopStatus`
//! partition invariants, `FanoutCollector` deadline cutoffs, `finish` vs
//! `finish_at_limit`, `FanoutError` paths, and JSON round-trips (#4406).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::fanout_answer::{
    Completeness, FanoutAnswer, FanoutCollector, FanoutError, HopStatus,
};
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
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Every `HopStatus` falls into exactly one of the three mutually
    /// exclusive classes: answer, policy exclusion, or leaves_partial.
    #[test]
    fn hop_status_partitions_all_variants(status in hop_status_strategy()) {
        let flags = [
            status.is_answer(),
            status.is_policy_exclusion(),
            status.leaves_partial(),
        ];
        let count = flags.into_iter().filter(|&b| b).count();
        prop_assert_eq!(count, 1);

        let encoded = serde_json::to_string(&status).unwrap();
        let decoded: HopStatus = serde_json::from_str(&encoded).unwrap();
        prop_assert_eq!(decoded, status);
    }

    /// Local-only answers omit completeness, provenance, and unanswered_peers
    /// from JSON for v1 wire compatibility.
    #[test]
    fn local_only_answer_omits_fanout_fields_in_json(
        local_results in prop::collection::vec(any::<u32>(), 0..=8),
        local_at in any::<u64>(),
        deadline in any::<u64>(),
        at_limit in any::<bool>(),
    ) {
        let collector = FanoutCollector::new(
            "local".to_owned(),
            local_results.clone(),
            local_at,
            deadline,
        );
        let answer = if at_limit {
            collector.finish_at_limit()
        } else {
            collector.finish()
        };
        prop_assert_eq!(&answer.results, &local_results);
        prop_assert_eq!(answer.completeness, None);
        prop_assert!(answer.provenance.is_empty());
        prop_assert!(answer.unanswered_peers.is_empty());

        let json = serde_json::to_value(&answer).unwrap();
        let obj = json.as_object().unwrap();
        prop_assert!(obj.contains_key("results"));
        prop_assert!(!obj.contains_key("completeness"));
        prop_assert!(!obj.contains_key("provenance"));
        prop_assert!(!obj.contains_key("unanswered_peers"));

        let decoded: FanoutAnswer<u32> = serde_json::from_value(json).unwrap();
        prop_assert_eq!(decoded, answer);
    }

    /// Multi-hop collection enforces strict deadline cutoff (`at >= deadline`
    /// -> `Timeout`), monotonic `hop_index` numbering, policy-exclusion vs
    /// partial completeness rules, and `finish` vs `finish_at_limit` handling
    /// of unrecorded peers.
    #[test]
    fn multi_hop_collection_invariants_and_json_roundtrip(
        local_results in prop::collection::vec(any::<u32>(), 0..=4),
        local_at in 0u64..1_000_000,
        deadline_delta in 1u64..10_000,
        peer_outcomes in prop::collection::vec(
            prop_oneof![
                // Answer arriving before or at/after deadline
                (prop::collection::vec(any::<u32>(), 0..=3), any::<bool>())
                    .prop_map(|(r, late)| (Some(r), None, late)),
                // Explicit non-answer status
                non_answer_status_strategy()
                    .prop_map(|st| (None, Some(st), false)),
                // Unrecorded peer
                Just((None, None, false)),
            ],
            1..=8,
        ),
        at_limit in any::<bool>(),
    ) {
        let deadline = local_at.saturating_add(deadline_delta);
        let mut collector = FanoutCollector::new(
            "local".to_owned(),
            local_results.clone(),
            local_at,
            deadline,
        );

        let mut expected_results = local_results.clone();
        let mut expected_unanswered = Vec::new();
        let mut expected_recorded_count = 0usize;

        for (idx, (maybe_res, maybe_status, late)) in peer_outcomes.iter().enumerate() {
            let peer = format!("peer-{idx}");
            collector.plan(&peer, vec!["local".to_owned(), peer.clone()]).unwrap();
            // Duplicate plan must fail with DuplicatePeer.
            prop_assert_eq!(
                collector.plan(&peer, vec![]),
                Err(FanoutError::DuplicatePeer(peer.clone()))
            );

            if let Some(res) = maybe_res {
                let at = if *late {
                    deadline
                } else {
                    deadline.saturating_sub(1)
                };
                collector
                    .record_answer(&peer, res.clone(), format!("sig-{idx}"), None, at)
                    .unwrap();
                // Second recording must fail with AlreadyRecorded.
                prop_assert_eq!(
                    collector.record_status(&peer, HopStatus::Timeout, at),
                    Err(FanoutError::AlreadyRecorded(peer.clone()))
                );
                expected_recorded_count += 1;
                if *late {
                    expected_unanswered.push(peer);
                } else {
                    expected_results.extend(res.iter().copied());
                }
            } else if let Some(status) = maybe_status {
                collector
                    .record_status(&peer, *status, local_at.saturating_add(1))
                    .unwrap();
                expected_recorded_count += 1;
                if status.leaves_partial() {
                    expected_unanswered.push(peer);
                }
            } else if !at_limit {
                expected_recorded_count += 1;
                expected_unanswered.push(peer);
            }
        }

        // Unknown peer and answer-status misuse fail closed.
        prop_assert_eq!(
            collector.record_status("unknown-peer", HopStatus::Timeout, local_at),
            Err(FanoutError::UnknownPeer("unknown-peer".to_owned()))
        );
        prop_assert_eq!(
            collector.record_status("peer-0", HopStatus::Answered, local_at),
            Err(FanoutError::StatusNeedsResponse(HopStatus::Answered))
        );
        prop_assert_eq!(
            collector.record_status("peer-0", HopStatus::Empty, local_at),
            Err(FanoutError::StatusNeedsResponse(HopStatus::Empty))
        );

        let answer = if at_limit {
            collector.finish_at_limit()
        } else {
            collector.finish()
        };

        prop_assert_eq!(&answer.results, &expected_results);
        prop_assert_eq!(&answer.unanswered_peers, &expected_unanswered);
        prop_assert_eq!(answer.provenance.len(), 1 + expected_recorded_count);
        for (i, entry) in answer.provenance.iter().enumerate() {
            prop_assert_eq!(entry.hop_index, u32::try_from(i).unwrap());
        }
        let expected_completeness = if expected_unanswered.is_empty() {
            Completeness::Complete
        } else {
            Completeness::Partial
        };
        prop_assert_eq!(answer.completeness, Some(expected_completeness));

        let roundtrip: FanoutAnswer<u32> =
            serde_json::from_str(&serde_json::to_string(&answer).unwrap()).unwrap();
        prop_assert_eq!(roundtrip, answer);
    }
}

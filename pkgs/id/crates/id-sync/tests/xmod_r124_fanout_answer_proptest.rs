//! Property-based tests for `fanout_answer` (Refs #11414, #4406).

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

proptest! {
    #[test]
    fn prop_hop_status_partition_and_local_only_json_roundtrip(
        status in arb_hop_status(),
        local_results in prop::collection::vec("[a-z0-9]{1,8}", 0..=8),
        local_at in any::<u64>(),
        deadline in any::<u64>(),
    ) {
        let flags = usize::from(status.is_answer())
            + usize::from(status.is_policy_exclusion())
            + usize::from(status.leaves_partial());
        prop_assert_eq!(flags, 1);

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

        let answer = collector.finish();
        prop_assert!(answer.is_local_only());
        prop_assert!(!answer.is_complete());
        prop_assert!(!answer.is_partial());
        prop_assert_eq!(answer.unanswered_count(), 0);
        prop_assert_eq!(&answer.results, &local_results);

        let Ok(json) = serde_json::to_string(&answer) else {
            return Err(TestCaseError::fail("failed to serialize local FanoutAnswer"));
        };
        prop_assert!(!json.contains("completeness"));
        prop_assert!(!json.contains("provenance"));
        prop_assert!(!json.contains("unanswered_peers"));

        let Ok(decoded) = serde_json::from_str::<FanoutAnswer<String>>(&json) else {
            return Err(TestCaseError::fail("failed to deserialize local FanoutAnswer"));
        };
        prop_assert_eq!(decoded, answer);
    }

    #[test]
    fn prop_deadline_enforcement_and_collector_error_paths(
        deadline in 10u64..100_000,
        at_offset in 0u64..200,
        late in any::<bool>(),
        remote_results in prop::collection::vec(any::<u32>(), 0..=6),
    ) {
        let mut collector = FanoutCollector::new("me".to_owned(), vec![1u32], 1, deadline);
        prop_assert!(collector.plan("peer-1", vec!["me".to_owned(), "peer-1".to_owned()]).is_ok());

        // Duplicate plan rejected.
        prop_assert_eq!(
            collector.plan("peer-1", vec!["me".to_owned(), "peer-1".to_owned()]),
            Err(FanoutError::DuplicatePeer("peer-1".to_owned()))
        );

        // Unknown peer rejected.
        prop_assert_eq!(
            collector.record_status("ghost", HopStatus::Unavailable, 5),
            Err(FanoutError::UnknownPeer("ghost".to_owned()))
        );

        // Answered / Empty via record_status rejected.
        prop_assert_eq!(
            collector.record_status("peer-1", HopStatus::Answered, 5),
            Err(FanoutError::StatusNeedsResponse(HopStatus::Answered))
        );
        prop_assert_eq!(
            collector.record_status("peer-1", HopStatus::Empty, 5),
            Err(FanoutError::StatusNeedsResponse(HopStatus::Empty))
        );

        let arrival = if late {
            deadline.saturating_add(at_offset)
        } else {
            deadline.saturating_sub(1).saturating_sub(at_offset % deadline)
        };
        prop_assert!(collector
            .record_answer(
                "peer-1",
                remote_results.clone(),
                "sig-1".to_owned(),
                Some("rcpt-1".to_owned()),
                arrival,
            )
            .is_ok());
        prop_assert_eq!(collector.recorded_count(), 1);
        prop_assert_eq!(collector.pending_count(), 0);

        // Double recording rejected.
        prop_assert_eq!(
            collector.record_status("peer-1", HopStatus::Timeout, deadline),
            Err(FanoutError::AlreadyRecorded("peer-1".to_owned()))
        );

        let answer = collector.finish();
        prop_assert_eq!(answer.provenance.len(), 2);
        let hop = &answer.provenance[1];
        if arrival >= deadline {
            prop_assert_eq!(hop.status, HopStatus::Timeout);
            prop_assert_eq!(hop.generated_at, deadline);
            prop_assert!(hop.responder_signature.is_none());
            prop_assert!(hop.receipt_digest.is_none());
            prop_assert!(answer.is_partial());
            prop_assert_eq!(answer.unanswered_peers, vec!["peer-1".to_owned()]);
            prop_assert_eq!(answer.results, vec![1u32]);
        } else {
            let expected_status = if remote_results.is_empty() {
                HopStatus::Empty
            } else {
                HopStatus::Answered
            };
            prop_assert_eq!(hop.status, expected_status);
            prop_assert_eq!(hop.generated_at, arrival);
            prop_assert_eq!(hop.responder_signature.as_deref(), Some("sig-1"));
            prop_assert_eq!(hop.receipt_digest.as_deref(), Some("rcpt-1"));
            prop_assert!(answer.is_complete());
            prop_assert!(answer.unanswered_peers.is_empty());
            prop_assert_eq!(answer.results.len(), 1 + remote_results.len());
        }
    }

    #[test]
    fn prop_completeness_provenance_and_finish_at_limit_invariants(
        outcomes in prop::collection::vec(proptest::option::of(arb_non_answer_status()), 1..=10),
        at_limit in any::<bool>(),
    ) {
        let deadline = 5_000u64;
        let mut collector = FanoutCollector::<u32>::new("origin".to_owned(), Vec::new(), 10, deadline);
        let mut expected_unanswered = Vec::new();
        let mut expected_hops = 1usize;

        for (idx, maybe_status) in outcomes.iter().enumerate() {
            let peer = format!("peer-{idx}");
            prop_assert!(collector.plan(&peer, vec!["origin".to_owned(), peer.clone()]).is_ok());
            match maybe_status {
                Some(status) => {
                    prop_assert!(collector.record_status(&peer, *status, 100).is_ok());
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
        for (i, entry) in answer.provenance.iter().enumerate() {
            prop_assert_eq!(entry.hop_index as usize, i);
        }
        prop_assert_eq!(&answer.unanswered_peers, &expected_unanswered);
        prop_assert_eq!(answer.unanswered_count(), expected_unanswered.len());
        if expected_unanswered.is_empty() {
            prop_assert_eq!(answer.completeness, Some(Completeness::Complete));
            prop_assert!(answer.is_complete());
        } else {
            prop_assert_eq!(answer.completeness, Some(Completeness::Partial));
            prop_assert!(answer.is_partial());
        }

        let Ok(json) = serde_json::to_string(&answer) else {
            return Err(TestCaseError::fail("serialize FanoutAnswer failed"));
        };
        let Ok(roundtrip) = serde_json::from_str::<FanoutAnswer<u32>>(&json) else {
            return Err(TestCaseError::fail("deserialize FanoutAnswer failed"));
        };
        prop_assert_eq!(roundtrip, answer);
    }
}

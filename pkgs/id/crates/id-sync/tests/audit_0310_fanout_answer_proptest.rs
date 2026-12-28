//! Property-based tests for `id_sync::fanout_answer` (Crate Audit 1A, Run 0310).
//!
//! Covers `HopStatus` exhaustive partition (`is_answer`, `is_policy_exclusion`,
//! `leaves_partial`), `FanoutCollector` planning/error contracts, deadline
//! enforcement, policy-exclusion completeness semantics, and `FanoutAnswer`
//! JSON round-trips including local-only v1 compatibility.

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

fn arb_absence_status() -> impl Strategy<Value = HopStatus> {
    prop_oneof![
        Just(HopStatus::Timeout),
        Just(HopStatus::Unavailable),
        Just(HopStatus::Refused),
        Just(HopStatus::BudgetExhausted),
        Just(HopStatus::ResultEvicted),
    ]
}

fn arb_exclusion_status() -> impl Strategy<Value = HopStatus> {
    prop_oneof![Just(HopStatus::Ineligible), Just(HopStatus::NotPermitted)]
}

proptest! {
    #[test]
    fn hop_status_partition_is_mutually_exclusive_and_exhaustive(status in arb_hop_status()) {
        let flags = [
            status.is_answer(),
            status.is_policy_exclusion(),
            status.leaves_partial(),
        ];
        let true_count = flags.iter().filter(|&&b| b).count();
        prop_assert_eq!(true_count, 1);

        let encoded = serde_json::to_string(&status)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        let decoded: HopStatus = serde_json::from_str(&encoded)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        prop_assert_eq!(decoded, status);
    }

    #[test]
    fn local_only_fanout_omits_optional_fields_and_round_trips(
        local_results in proptest::collection::vec("[a-z0-9]{1,8}", 0..8),
        local_at in any::<u64>(),
        deadline in any::<u64>(),
    ) {
        let collector = FanoutCollector::new("local".to_owned(), local_results.clone(), local_at, deadline);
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

        let json = serde_json::to_string(&answer)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        prop_assert!(!json.contains("completeness"));
        prop_assert!(!json.contains("provenance"));
        prop_assert!(!json.contains("unanswered_peers"));

        let decoded: FanoutAnswer<String> = serde_json::from_str(&json)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        prop_assert_eq!(decoded, answer);
    }

    #[test]
    fn answered_and_policy_excluded_remotes_yield_complete_answer(
        local_val in "[a-z]{1,6}",
        remote_vals in proptest::collection::vec("[a-z]{1,6}", 0..4),
        exclusion in arb_exclusion_status(),
        deadline in 100_u64..1_000_000_u64,
    ) {
        let mut collector = FanoutCollector::new("origin".to_owned(), vec![local_val], 10, deadline);
        collector
            .plan("peer-a", vec!["origin".to_owned(), "peer-a".to_owned()])
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        collector
            .plan("peer-b", vec!["origin".to_owned(), "peer-b".to_owned()])
            .map_err(|err| TestCaseError::fail(err.to_string()))?;

        // Duplicate plan must be rejected.
        prop_assert_eq!(
            collector.plan("peer-a", vec!["origin".to_owned(), "peer-a".to_owned()]),
            Err(FanoutError::DuplicatePeer("peer-a".to_owned()))
        );
        // Unknown peer must be rejected.
        prop_assert_eq!(
            collector.record_status("peer-unknown", HopStatus::Timeout, 50),
            Err(FanoutError::UnknownPeer("peer-unknown".to_owned()))
        );
        // Answered/Empty cannot be recorded via record_status.
        prop_assert_eq!(
            collector.record_status("peer-a", HopStatus::Answered, 50),
            Err(FanoutError::StatusNeedsResponse(HopStatus::Answered))
        );

        collector
            .record_answer("peer-a", remote_vals, "sig-a".to_owned(), None, deadline - 1)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        collector
            .record_status("peer-b", exclusion, 50)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;

        // Already recorded peer must be rejected.
        prop_assert_eq!(
            collector.record_status("peer-b", HopStatus::Timeout, 60),
            Err(FanoutError::AlreadyRecorded("peer-b".to_owned()))
        );

        prop_assert_eq!(collector.planned_count(), 2);
        prop_assert_eq!(collector.recorded_count(), 2);
        prop_assert_eq!(collector.pending_count(), 0);

        let answer = collector.finish();
        prop_assert!(answer.is_complete());
        prop_assert_eq!(answer.completeness, Some(Completeness::Complete));
        prop_assert_eq!(answer.unanswered_count(), 0);
        prop_assert_eq!(answer.provenance.len(), 3);

        let json = serde_json::to_string(&answer)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        let decoded: FanoutAnswer<String> = serde_json::from_str(&json)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        prop_assert_eq!(decoded, answer);
    }

    #[test]
    fn absence_status_marks_answer_partial_and_lists_unanswered_peer(
        absence in arb_absence_status(),
        deadline in 100_u64..100_000_u64,
    ) {
        let mut collector: FanoutCollector<u32> =
            FanoutCollector::new("origin".to_owned(), vec![1], 10, deadline);
        collector
            .plan("peer-miss", vec!["origin".to_owned(), "peer-miss".to_owned()])
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        collector
            .record_status("peer-miss", absence, 50)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;

        let answer = collector.finish();
        prop_assert!(answer.is_partial());
        prop_assert_eq!(answer.completeness, Some(Completeness::Partial));
        prop_assert_eq!(answer.unanswered_peers, vec!["peer-miss".to_owned()]);
    }
}

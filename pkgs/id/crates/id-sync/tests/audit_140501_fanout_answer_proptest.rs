//! Property-based audit tests for `id_sync::fanout_answer` (run 20261226-140501).
//!
//! Covers `HopStatus` partition invariants (`is_answer`, `is_policy_exclusion`,
//! `leaves_partial`), local-only v1 JSON compatibility, `FanoutCollector`
//! deadline cutoff (`at >= deadline` -> `Timeout` + `Partial`), policy
//! exclusion preservation of `Completeness::Complete`, duplicate/unknown peer
//! error paths, and `FanoutAnswer` serde round-trips.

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

fn non_answer_partial_status_strategy() -> impl Strategy<Value = HopStatus> {
    prop_oneof![
        Just(HopStatus::Timeout),
        Just(HopStatus::Unavailable),
        Just(HopStatus::Refused),
        Just(HopStatus::BudgetExhausted),
        Just(HopStatus::ResultEvicted),
    ]
}

fn policy_exclusion_status_strategy() -> impl Strategy<Value = HopStatus> {
    prop_oneof![Just(HopStatus::Ineligible), Just(HopStatus::NotPermitted)]
}

proptest! {
    /// Every `HopStatus` belongs to exactly one of the three disjoint classes:
    /// `is_answer`, `is_policy_exclusion`, or `leaves_partial`.
    #[test]
    fn hop_status_forms_exact_three_way_partition(status in hop_status_strategy()) {
        let flags = [
            status.is_answer(),
            status.is_policy_exclusion(),
            status.leaves_partial(),
        ];
        let count = flags.into_iter().filter(|b| *b).count();
        prop_assert_eq!(count, 1);
    }

    /// With zero planned remotes, `FanoutCollector::finish` produces a v1
    /// local-only answer whose completeness is `None` and whose JSON omits
    /// the fan-out metadata fields.
    #[test]
    fn local_only_fanout_preserves_v1_json_shape(
        local_items in prop::collection::vec(any::<u32>(), 0..=16),
        local_at in any::<u64>(),
        deadline in any::<u64>(),
    ) {
        let collector = FanoutCollector::new(String::from("local"), local_items.clone(), local_at, deadline);
        prop_assert_eq!(collector.planned_count(), 0);
        prop_assert_eq!(collector.recorded_count(), 0);
        prop_assert_eq!(collector.pending_count(), 0);

        let answer = collector.finish();
        prop_assert_eq!(&answer.results, &local_items);
        prop_assert_eq!(answer.completeness, None);
        prop_assert_eq!(answer.unanswered_count(), 0);

        let json = serde_json::to_string(&answer).unwrap();
        prop_assert!(!json.contains("completeness"));
        let decoded: FanoutAnswer<u32> = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(decoded, answer);
    }

    /// Answers arriving strictly before `deadline` keep their results and
    /// yield `Completeness::Complete` (even alongside policy exclusions),
    /// whereas answers arriving at or after `deadline` are downgraded to
    /// `HopStatus::Timeout` and force `Completeness::Partial`.
    #[test]
    fn deadline_cutoff_and_policy_exclusions_determine_completeness(
        deadline in 10_u64..=100_000_u64,
        early_delta in 1_u64..=10_u64,
        late_delta in 0_u64..=10_000_u64,
        remote_items in prop::collection::vec(any::<u32>(), 1..=8),
        excl_status in policy_exclusion_status_strategy(),
    ) {
        // Case 1: on-time answer + policy exclusion => Complete.
        let mut c_ok = FanoutCollector::<u32>::new(String::from("local"), vec![1], 0, deadline);
        c_ok.plan("peer-ok", vec![String::from("local"), String::from("peer-ok")]).unwrap();
        c_ok.plan("peer-excl", vec![String::from("local"), String::from("peer-excl")]).unwrap();
        c_ok.record_answer(
            "peer-ok",
            remote_items.clone(),
            String::from("sig-ok"),
            None,
            deadline - early_delta,
        )
        .unwrap();
        c_ok.record_status("peer-excl", excl_status, deadline - early_delta).unwrap();
        let ans_ok = c_ok.finish();
        prop_assert_eq!(ans_ok.completeness, Some(Completeness::Complete));
        prop_assert_eq!(ans_ok.unanswered_count(), 0);
        prop_assert_eq!(ans_ok.results.len(), 1 + remote_items.len());

        // Case 2: late answer (at >= deadline) => Timeout, results dropped, Partial.
        let mut c_late = FanoutCollector::<u32>::new(String::from("local"), vec![1], 0, deadline);
        c_late.plan("peer-late", vec![String::from("local"), String::from("peer-late")]).unwrap();
        c_late.record_answer(
            "peer-late",
            remote_items,
            String::from("sig-late"),
            None,
            deadline.saturating_add(late_delta),
        )
        .unwrap();
        let ans_late = c_late.finish();
        prop_assert_eq!(ans_late.completeness, Some(Completeness::Partial));
        prop_assert_eq!(ans_late.unanswered_count(), 1);
        prop_assert_eq!(ans_late.results, vec![1]);
    }

    /// `FanoutCollector` rejects duplicate planning, unknown peers, double
    /// recording, and passing answer statuses (`Answered`/`Empty`) to
    /// `record_status`, while any `leaves_partial` status forces `Partial`.
    #[test]
    fn collector_error_paths_and_partial_status_propagation(
        partial_status in non_answer_partial_status_strategy(),
        deadline in 100_u64..=10_000_u64,
    ) {
        let mut c = FanoutCollector::<u32>::new(String::from("local"), Vec::new(), 0, deadline);
        c.plan("p1", vec![String::from("local"), String::from("p1")]).unwrap();

        prop_assert!(matches!(
            c.plan("p1", vec![String::from("local"), String::from("p1")]),
            Err(FanoutError::DuplicatePeer(_))
        ));
        prop_assert!(matches!(
            c.record_status("unknown", partial_status, 10),
            Err(FanoutError::UnknownPeer(_))
        ));
        prop_assert!(matches!(
            c.record_status("p1", HopStatus::Answered, 10),
            Err(FanoutError::StatusNeedsResponse(HopStatus::Answered))
        ));
        prop_assert!(matches!(
            c.record_status("p1", HopStatus::Empty, 10),
            Err(FanoutError::StatusNeedsResponse(HopStatus::Empty))
        ));

        c.record_status("p1", partial_status, 10).unwrap();
        prop_assert!(matches!(
            c.record_status("p1", partial_status, 11),
            Err(FanoutError::AlreadyRecorded(_))
        ));

        let ans = c.finish();
        prop_assert_eq!(ans.completeness, Some(Completeness::Partial));
        prop_assert_eq!(ans.unanswered_count(), 1);
    }
}

//! Property-based tests for `id_sync::fanout_answer`.
//!
//! Covers `HopStatus` classification invariants, local-only v1 compatibility,
//! `FanoutCollector` error handling, strict deadline cutoffs, `finish` vs.
//! `finish_at_limit` completeness, and JSON round-trips.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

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

#[test]
fn hop_status_predicates_partition_all_variants() {
    for status in ALL_STATUSES {
        let count = usize::from(status.is_answer())
            + usize::from(status.is_policy_exclusion())
            + usize::from(status.leaves_partial());
        assert_eq!(
            count, 1,
            "status {status:?} must belong to exactly one class"
        );
    }
}

#[test]
fn collector_rejects_duplicate_unknown_already_recorded_and_answer_status() {
    let mut collector = FanoutCollector::<u64>::new("local".to_owned(), vec![1], 10, 100);
    assert_eq!(collector.deadline(), 100);
    assert_eq!(collector.plan("peer-a", vec!["peer-a".to_owned()]), Ok(()));
    assert_eq!(
        collector.plan("peer-a", vec!["peer-a".to_owned()]),
        Err(FanoutError::DuplicatePeer("peer-a".to_owned()))
    );
    assert_eq!(
        collector.record_status("missing", HopStatus::Timeout, 50),
        Err(FanoutError::UnknownPeer("missing".to_owned()))
    );
    assert_eq!(
        collector.record_status("peer-a", HopStatus::Answered, 50),
        Err(FanoutError::StatusNeedsResponse(HopStatus::Answered))
    );
    assert_eq!(
        collector.record_status("peer-a", HopStatus::Empty, 50),
        Err(FanoutError::StatusNeedsResponse(HopStatus::Empty))
    );
    assert_eq!(
        collector.record_status("peer-a", HopStatus::Unavailable, 50),
        Ok(())
    );
    assert_eq!(
        collector.record_status("peer-a", HopStatus::Timeout, 60),
        Err(FanoutError::AlreadyRecorded("peer-a".to_owned()))
    );
}

proptest! {
    #[test]
    fn local_only_finish_omits_fanout_fields_in_json(
        local in prop::collection::vec(any::<u64>(), 0..8),
        local_at in any::<u64>(),
        deadline in any::<u64>(),
    ) {
        let collector = FanoutCollector::new("local".to_owned(), local.clone(), local_at, deadline);
        prop_assert_eq!(collector.planned_count(), 0);
        prop_assert_eq!(collector.recorded_count(), 0);
        prop_assert_eq!(collector.pending_count(), 0);

        let answer = collector.finish();
        prop_assert!(answer.is_local_only());
        prop_assert!(!answer.is_complete());
        prop_assert!(!answer.is_partial());
        prop_assert_eq!(answer.unanswered_count(), 0);
        prop_assert_eq!(&answer.results, &local);

        let json = serde_json::to_value(&answer).unwrap();
        let obj = json.as_object().unwrap();
        prop_assert!(!obj.contains_key("completeness"));
        prop_assert!(!obj.contains_key("provenance"));
        prop_assert!(!obj.contains_key("unanswered_peers"));

        let decoded: FanoutAnswer<u64> = serde_json::from_value(json).unwrap();
        prop_assert_eq!(decoded, answer);
    }

    #[test]
    fn deadline_cutoffs_and_completeness_match_hop_outcomes(
        local in prop::collection::vec(any::<u64>(), 0..4),
        deadline in 10u64..10_000,
        outcomes in prop::collection::vec(
            prop_oneof![
                (prop::collection::vec(any::<u64>(), 0..4), 0u64..20_000).prop_map(|(r, at)| (Some(r), None, at)),
                arb_non_answer_status().prop_map(|s| (None, Some(s), 5u64)),
                Just((None, None, 0u64)),
            ],
            1..10,
        ),
    ) {
        let mut collector = FanoutCollector::new("local".to_owned(), local.clone(), 0, deadline);
        let mut expected_results = local;
        let mut expected_unanswered = Vec::new();

        for (idx, (maybe_res, maybe_status, at)) in outcomes.iter().enumerate() {
            let peer = format!("peer-{idx}");
            collector.plan(&peer, vec![peer.clone()]).unwrap();
            if let Some(res) = maybe_res {
                collector
                    .record_answer(&peer, res.clone(), format!("sig-{idx}"), None, *at)
                    .unwrap();
                if *at < deadline {
                    expected_results.extend(res.iter().copied());
                } else {
                    expected_unanswered.push(peer);
                }
            } else if let Some(status) = maybe_status {
                collector.record_status(&peer, *status, *at).unwrap();
                if status.leaves_partial() {
                    expected_unanswered.push(peer);
                }
            } else {
                // Unrecorded planned peer becomes Timeout on finish().
                expected_unanswered.push(peer);
            }
            prop_assert_eq!(
                collector.planned_count(),
                collector.recorded_count() + collector.pending_count()
            );
        }

        let answer = collector.finish();
        prop_assert_eq!(&answer.results, &expected_results);
        prop_assert_eq!(&answer.unanswered_peers, &expected_unanswered);
        prop_assert_eq!(answer.unanswered_count(), expected_unanswered.len());
        prop_assert_eq!(answer.provenance.len(), outcomes.len() + 1);

        if expected_unanswered.is_empty() {
            prop_assert!(answer.is_complete());
            prop_assert_eq!(answer.completeness, Some(Completeness::Complete));
        } else {
            prop_assert!(answer.is_partial());
            prop_assert_eq!(answer.completeness, Some(Completeness::Partial));
        }

        let encoded = serde_json::to_string(&answer).unwrap();
        let decoded: FanoutAnswer<u64> = serde_json::from_str(&encoded).unwrap();
        prop_assert_eq!(decoded, answer);
    }

    #[test]
    fn finish_at_limit_omits_unasked_remotes_and_stays_complete(
        answered_count in 1usize..5,
        unasked_count in 1usize..5,
    ) {
        let mut collector = FanoutCollector::<u64>::new("local".to_owned(), Vec::new(), 0, 1_000);
        let total = answered_count + unasked_count;
        for idx in 0..total {
            let peer = format!("p-{idx}");
            collector.plan(&peer, vec![peer.clone()]).unwrap();
        }
        for idx in 0..answered_count {
            let peer = format!("p-{idx}");
            collector
                .record_answer(&peer, vec![u64::try_from(idx).unwrap()], "sig".to_owned(), None, 50)
                .unwrap();
        }
        let answer = collector.finish_at_limit();
        prop_assert!(answer.is_complete());
        prop_assert_eq!(answer.unanswered_count(), 0);
        prop_assert_eq!(answer.provenance.len(), answered_count + 1);
    }
}

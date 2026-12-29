//! Property-based tests for `id_sync::fanout_answer`:
//! `HopStatus` partition invariants, v1 local-only serialization compatibility,
//! `FanoutCollector` deadline/timeout/completeness semantics, policy-exclusion
//! scoping, and duplicate/unknown-peer error paths.

use id_sync::fanout_answer::{Completeness, FanoutAnswer, FanoutCollector, FanoutError, HopStatus};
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
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn hop_status_predicates_form_exact_three_way_partition(status in arb_hop_status()) {
        let a = status.is_answer();
        let p = status.is_policy_exclusion();
        let l = status.leaves_partial();
        let count = usize::from(a) + usize::from(p) + usize::from(l);
        prop_assert_eq!(count, 1, "HopStatus must fall into exactly one partition");
    }

    #[test]
    fn local_only_answer_omits_v2_fields_and_roundtrips_json(
        local_results in prop::collection::vec(any::<u32>(), 0..16),
        local_at in 1_000u64..1_000_000,
        deadline in 1_000u64..1_000_000,
    ) {
        let collector = FanoutCollector::new("local".to_owned(), local_results.clone(), local_at, deadline);
        prop_assert_eq!(collector.planned_count(), 0);
        prop_assert_eq!(collector.recorded_count(), 0);
        prop_assert_eq!(collector.pending_count(), 0);

        let answer = collector.finish();
        prop_assert!(answer.is_local_only());
        prop_assert!(!answer.is_complete());
        prop_assert!(!answer.is_partial());
        prop_assert_eq!(answer.unanswered_count(), 0);
        prop_assert_eq!(&answer.results, &local_results);

        let val = match serde_json::to_value(&answer) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("to_value failed: {err}"))),
        };
        prop_assert!(val.get("completeness").is_none());
        prop_assert!(val.get("provenance").is_none());
        prop_assert!(val.get("unanswered_peers").is_none());

        let roundtripped: FanoutAnswer<u32> = match serde_json::from_value(val) {
            Ok(a) => a,
            Err(err) => return Err(TestCaseError::fail(format!("from_value failed: {err}"))),
        };
        prop_assert_eq!(roundtripped, answer);
    }

    #[test]
    fn collector_completeness_and_unanswered_peers_match_hop_outcomes(
        local_results in prop::collection::vec(any::<u16>(), 0..4),
        outcomes in prop::collection::vec(
            (
                prop::option::of(prop::collection::vec(any::<u16>(), 0..4)),
                arb_non_answer_status(),
                any::<bool>(),
            ),
            1..8,
        ),
    ) {
        let deadline = 5_000u64;
        let mut collector = FanoutCollector::new("origin".to_owned(), local_results.clone(), 1_000, deadline);

        let mut expected_results = local_results;
        let mut expected_unanswered = Vec::new();

        for (idx, (maybe_answer, status, arrive_before_deadline)) in outcomes.iter().enumerate() {
            let peer_id = format!("peer-{idx}");
            if let Err(err) = collector.plan(&peer_id, vec!["origin".to_owned(), peer_id.clone()]) {
                return Err(TestCaseError::fail(format!("plan failed: {err}")));
            }
            if let Some(res) = maybe_answer {
                // Production contract: an answer at or after the deadline
                // is a timeout; "before the deadline" is strictly before.
                let at = if *arrive_before_deadline { deadline - 1 } else { deadline + 1 };
                if let Err(err) = collector.record_answer(
                    &peer_id,
                    res.clone(),
                    format!("sig-{idx}"),
                    None,
                    at,
                ) {
                    return Err(TestCaseError::fail(format!("record_answer failed: {err}")));
                }
                if *arrive_before_deadline {
                    expected_results.extend(res.iter().copied());
                } else {
                    expected_unanswered.push(peer_id);
                }
            } else {
                if let Err(err) = collector.record_status(&peer_id, *status, deadline - 10) {
                    return Err(TestCaseError::fail(format!("record_status failed: {err}")));
                }
                if status.leaves_partial() {
                    expected_unanswered.push(peer_id);
                }
            }
        }

        prop_assert_eq!(collector.planned_count(), outcomes.len());
        prop_assert_eq!(collector.recorded_count(), outcomes.len());
        prop_assert_eq!(collector.pending_count(), 0);

        let answer = collector.finish();
        prop_assert_eq!(&answer.results, &expected_results);
        prop_assert_eq!(&answer.unanswered_peers, &expected_unanswered);
        prop_assert_eq!(answer.provenance.len(), outcomes.len() + 1);
        if expected_unanswered.is_empty() {
            prop_assert_eq!(answer.completeness, Some(Completeness::Complete));
            prop_assert!(answer.is_complete());
        } else {
            prop_assert_eq!(answer.completeness, Some(Completeness::Partial));
            prop_assert!(answer.is_partial());
        }
    }

    #[test]
    fn unrecorded_planned_remotes_default_to_timeout_and_partial(
        num_peers in 1usize..6,
    ) {
        let mut collector = FanoutCollector::<u8>::new("origin".to_owned(), Vec::new(), 1_000, 2_000);
        for idx in 0..num_peers {
            let peer = format!("silent-{idx}");
            if let Err(err) = collector.plan(&peer, vec!["origin".to_owned(), peer.clone()]) {
                return Err(TestCaseError::fail(format!("plan failed: {err}")));
            }
        }
        prop_assert_eq!(collector.pending_count(), num_peers);

        let answer = collector.finish();
        prop_assert!(answer.is_partial());
        prop_assert_eq!(answer.unanswered_count(), num_peers);
        for entry in answer.provenance.iter().skip(1) {
            prop_assert_eq!(entry.status, HopStatus::Timeout);
        }
    }
}

#[test]
fn collector_error_paths_unknown_duplicate_and_status_needs_response() {
    let mut collector = FanoutCollector::<u8>::new("origin".to_owned(), Vec::new(), 1_000, 2_000);
    assert!(
        collector
            .plan("p1", vec!["origin".to_owned(), "p1".to_owned()])
            .is_ok()
    );
    assert_eq!(
        collector.plan("p1", vec!["origin".to_owned(), "p1".to_owned()]),
        Err(FanoutError::DuplicatePeer("p1".to_owned()))
    );
    assert_eq!(
        collector.record_status("unknown", HopStatus::Unavailable, 1_500),
        Err(FanoutError::UnknownPeer("unknown".to_owned()))
    );
    assert_eq!(
        collector.record_status("p1", HopStatus::Answered, 1_500),
        Err(FanoutError::StatusNeedsResponse(HopStatus::Answered))
    );
    assert_eq!(
        collector.record_status("p1", HopStatus::Empty, 1_500),
        Err(FanoutError::StatusNeedsResponse(HopStatus::Empty))
    );
    assert!(
        collector
            .record_status("p1", HopStatus::Refused, 1_500)
            .is_ok()
    );
    assert_eq!(
        collector.record_status("p1", HopStatus::Timeout, 1_600),
        Err(FanoutError::AlreadyRecorded("p1".to_owned()))
    );
}

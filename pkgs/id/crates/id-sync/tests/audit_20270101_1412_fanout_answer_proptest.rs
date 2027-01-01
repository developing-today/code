//! Property-based tests for `id_sync::fanout_answer` invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::BTreeSet;

use id_sync::fanout_answer::{
    Completeness, FanoutCollector, FanoutError, HopStatus,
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

fn peer_id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,11}".prop_map(|s| s)
}

proptest! {
    #[test]
    fn hop_status_classification_is_mutually_exclusive_and_exhaustive(
        status in hop_status_strategy(),
    ) {
        let answer = status.is_answer();
        let policy = status.is_policy_exclusion();
        let partial = status.leaves_partial();

        let count = u8::from(answer) + u8::from(policy) + u8::from(partial);
        prop_assert_eq!(count, 1);

        let encoded =
            serde_json::to_string(&status).map_err(|e| TestCaseError::fail(e.to_string()))?;
        let decoded: HopStatus =
            serde_json::from_str(&encoded).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(decoded, status);
    }

    #[test]
    fn local_only_collector_has_no_provenance_or_completeness(
        local_peer in peer_id_strategy(),
        local_items in prop::collection::vec("[a-z0-9]{1,6}", 0..8),
        local_at in any::<u64>(),
        deadline in any::<u64>(),
    ) {
        let collector = FanoutCollector::new(local_peer, local_items.clone(), local_at, deadline);
        prop_assert_eq!(collector.deadline(), deadline);
        prop_assert_eq!(collector.planned_count(), 0);
        prop_assert_eq!(collector.recorded_count(), 0);
        prop_assert_eq!(collector.pending_count(), 0);

        let answer = collector.finish();
        prop_assert!(answer.is_local_only());
        prop_assert!(!answer.is_complete());
        prop_assert!(!answer.is_partial());
        prop_assert_eq!(answer.unanswered_count(), 0);
        prop_assert_eq!(answer.completeness, None);
        prop_assert!(answer.provenance.is_empty());
        prop_assert!(answer.unanswered_peers.is_empty());
        prop_assert_eq!(answer.results, local_items);
    }

    #[test]
    fn duplicate_plan_and_unknown_peer_errors_are_rejected(
        local_peer in peer_id_strategy(),
        peer in peer_id_strategy(),
        missing in peer_id_strategy(),
        deadline in 1_u64..10_000_u64,
        status in non_answer_status_strategy(),
    ) {
        prop_assume!(peer != missing);
        let mut collector: FanoutCollector<String> =
            FanoutCollector::new(local_peer, Vec::new(), 0, deadline);
        prop_assert_eq!(collector.plan(&peer, vec!["me".to_owned(), peer.clone()]), Ok(()));
        prop_assert_eq!(
            collector.plan(&peer, vec!["me".to_owned(), peer.clone()]),
            Err(FanoutError::DuplicatePeer(peer.clone()))
        );
        prop_assert_eq!(collector.planned_count(), 1);
        prop_assert_eq!(collector.pending_count(), 1);

        prop_assert_eq!(
            collector.record_status(&missing, status, 0),
            Err(FanoutError::UnknownPeer(missing.clone()))
        );
        prop_assert_eq!(
            collector.record_answer(&missing, Vec::new(), "sig".to_owned(), None, 0),
            Err(FanoutError::UnknownPeer(missing))
        );
    }

    #[test]
    fn record_status_rejects_answer_variants(
        local_peer in peer_id_strategy(),
        peer in peer_id_strategy(),
        at in any::<u64>(),
        answer_status in prop_oneof![Just(HopStatus::Answered), Just(HopStatus::Empty)],
    ) {
        let mut collector: FanoutCollector<String> =
            FanoutCollector::new(local_peer, Vec::new(), 0, 100);
        prop_assert_eq!(collector.plan(&peer, vec![peer.clone()]), Ok(()));
        prop_assert_eq!(
            collector.record_status(&peer, answer_status, at),
            Err(FanoutError::StatusNeedsResponse(answer_status))
        );
        prop_assert_eq!(collector.recorded_count(), 0);
        prop_assert_eq!(collector.pending_count(), 1);
    }

    #[test]
    fn answer_at_or_after_deadline_becomes_timeout_and_drops_results(
        local_peer in peer_id_strategy(),
        peer in peer_id_strategy(),
        results in prop::collection::vec("[a-z0-9]{1,6}", 1..5),
        deadline in 0_u64..1000_u64,
        offset in 0_u64..500_u64,
    ) {
        let at = deadline.saturating_add(offset);
        let mut collector = FanoutCollector::new(local_peer, Vec::new(), 0, deadline);
        prop_assert_eq!(collector.plan(&peer, vec![peer.clone()]), Ok(()));
        prop_assert_eq!(
            collector.record_answer(
                &peer,
                results,
                "sig-late".to_owned(),
                Some("digest".to_owned()),
                at,
            ),
            Ok(())
        );
        prop_assert_eq!(collector.recorded_count(), 1);
        prop_assert_eq!(collector.pending_count(), 0);

        let answer = collector.finish();
        prop_assert!(answer.is_partial());
        prop_assert_eq!(answer.completeness, Some(Completeness::Partial));
        prop_assert!(answer.results.is_empty());
        prop_assert_eq!(answer.unanswered_peers, vec![peer.clone()]);
        prop_assert_eq!(answer.provenance.len(), 2);
        prop_assert_eq!(answer.provenance[1].status, HopStatus::Timeout);
        prop_assert_eq!(&answer.provenance[1].responder_signature, &None);
        prop_assert_eq!(&answer.provenance[1].receipt_digest, &None);
        prop_assert_eq!(answer.provenance[1].generated_at, deadline);
    }

    #[test]
    fn finish_and_finish_at_limit_preserve_completeness_and_unanswered_invariants(
        local_peer in peer_id_strategy(),
        local_items in prop::collection::vec("[a-z0-9]{1,5}", 0..4),
        peers_raw in prop::collection::vec(
            (peer_id_strategy(), non_answer_status_strategy(), prop::bool::ANY),
            1..8,
        ),
        deadline in 10_u64..10_000_u64,
    ) {
        let mut seen = BTreeSet::new();
        let mut peers = Vec::new();
        for (peer, status, record_now) in peers_raw {
            if seen.insert(peer.clone()) {
                peers.push((peer, status, record_now));
            }
        }
        prop_assume!(!peers.is_empty());

        let mut collector_full: FanoutCollector<String> =
            FanoutCollector::new(local_peer.clone(), local_items.clone(), 0, deadline);
        let mut collector_limit: FanoutCollector<String> =
            FanoutCollector::new(local_peer, local_items, 0, deadline);

        let mut expected_recorded = 0_usize;
        let mut expected_partial_recorded = 0_usize;
        let mut expected_partial_full = 0_usize;

        for (peer, status, record_now) in &peers {
            prop_assert_eq!(collector_full.plan(peer, vec![peer.clone()]), Ok(()));
            prop_assert_eq!(collector_limit.plan(peer, vec![peer.clone()]), Ok(()));
            if *record_now {
                expected_recorded = expected_recorded.saturating_add(1);
                prop_assert_eq!(
                    collector_full.record_status(peer, *status, deadline.saturating_sub(1)),
                    Ok(())
                );
                prop_assert_eq!(
                    collector_limit.record_status(peer, *status, deadline.saturating_sub(1)),
                    Ok(())
                );
                if status.leaves_partial() {
                    expected_partial_recorded = expected_partial_recorded.saturating_add(1);
                    expected_partial_full = expected_partial_full.saturating_add(1);
                }
            } else {
                expected_partial_full = expected_partial_full.saturating_add(1);
            }
        }

        let ans_full = collector_full.finish();
        prop_assert_eq!(ans_full.provenance.len(), peers.len().saturating_add(1));
        prop_assert_eq!(ans_full.unanswered_count(), expected_partial_full);
        prop_assert_eq!(ans_full.is_complete(), expected_partial_full == 0);
        prop_assert_eq!(ans_full.is_partial(), expected_partial_full > 0);
        prop_assert_eq!(
            ans_full.completeness,
            Some(if expected_partial_full == 0 {
                Completeness::Complete
            } else {
                Completeness::Partial
            })
        );

        let ans_limit = collector_limit.finish_at_limit();
        prop_assert_eq!(ans_limit.provenance.len(), expected_recorded.saturating_add(1));
        prop_assert_eq!(ans_limit.unanswered_count(), expected_partial_recorded);
        prop_assert_eq!(ans_limit.is_complete(), expected_partial_recorded == 0);
        prop_assert_eq!(ans_limit.is_partial(), expected_partial_recorded > 0);
    }
}

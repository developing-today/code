//! Property-based and boundary tests for `federation::slices::b15_peer_priority`.
//!
//! Verifies deterministic priority/position ordering, opt-in routing advice
//! demotion without eligibility mutation, policy-class gating and skip reasons,
//! local-first search enforcement, result deduplication across sources,
//! limit/deadline/exhaustion stopping, and per-peer absence/gap accounting.

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b15_peer_priority::{
    Answer, Next, RemoteEntry, RoutingAdvice, Search, SearchError, SkipReason, Source, StopReason,
    plan,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use id_sync::federation::slices::b31_peer_classes::{PeerClass, PeerPolicy};
use proptest::prelude::*;

fn make_policy(
    peer_id: &str,
    class: PeerClass,
    valid_from: Option<u64>,
    expires_at: Option<u64>,
) -> PeerPolicy {
    PeerPolicy {
        peer_id: peer_id.to_owned(),
        class,
        operations: BTreeSet::new(),
        relay_granted: false,
        scope: "sync:read".to_owned(),
        policy_version: 1,
        valid_from,
        expires_at,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn plan_orders_by_priority_breaks_ties_by_position_and_demotes_down_advice(
        req_bytes in any::<[u8; 32]>(),
        p_a in 0u32..50u32,
        p_b in 0u32..50u32,
        p_c in 0u32..50u32,
        mark_a_down in any::<bool>(),
        mark_b_down in any::<bool>(),
        now in 100u64..10_000u64,
    ) {
        let req_id = RequestId(req_bytes);
        let remotes = vec![
            RemoteEntry { peer_id: "peer-a".to_owned(), priority: p_a },
            RemoteEntry { peer_id: "peer-b".to_owned(), priority: p_b },
            RemoteEntry { peer_id: "peer-c".to_owned(), priority: p_c },
            RemoteEntry { peer_id: "peer-a".to_owned(), priority: 0 },
        ];
        let mut policies = BTreeMap::new();
        policies.insert("peer-a".to_owned(), make_policy("peer-a", PeerClass::FullyTrusted, Some(0), None));
        policies.insert("peer-b".to_owned(), make_policy("peer-b", PeerClass::AcceptSignedFrom, Some(0), None));
        policies.insert("peer-c".to_owned(), make_policy("peer-c", PeerClass::FullyTrusted, Some(0), None));
        let disabled = BTreeSet::new();

        let mut down = BTreeSet::new();
        if mark_a_down {
            down.insert("peer-a".to_owned());
        }
        if mark_b_down {
            down.insert("peer-b".to_owned());
        }
        let advice = RoutingAdvice { down: down.clone() };

        let planned = plan(req_id, &remotes, &policies, &disabled, Some(&advice), now);
        prop_assert_eq!(planned.request_id, req_id);
        prop_assert_eq!(planned.eligible_count(), 3);
        prop_assert_eq!(planned.skipped_count(), 1);
        prop_assert!(!planned.is_empty());
        prop_assert_eq!(
            planned.skipped,
            vec![("peer-a".to_owned(), SkipReason::DuplicateEntry)]
        );

        let mut expected = vec![
            (down.contains("peer-a"), p_a, 0usize, "peer-a".to_owned()),
            (down.contains("peer-b"), p_b, 1usize, "peer-b".to_owned()),
            (down.contains("peer-c"), p_c, 2usize, "peer-c".to_owned()),
        ];
        expected.sort_by_key(|(is_down, prio, pos, _)| (*is_down, *prio, *pos));
        let expected_order: Vec<String> = expected.into_iter().map(|(_, _, _, id)| id).collect();
        prop_assert_eq!(planned.order.clone(), expected_order);

        // Deterministic on repeated calls with identical inputs.
        let planned_again = plan(req_id, &remotes, &policies, &disabled, Some(&advice), now);
        prop_assert_eq!(planned_again.order, planned.order);
    }

    #[test]
    fn plan_skip_reasons_enforce_policy_gate(
        req_bytes in any::<[u8; 32]>(),
        now in 500u64..10_000u64,
    ) {
        let req_id = RequestId(req_bytes);
        let remotes = vec![
            RemoteEntry { peer_id: "no-pol".to_owned(), priority: 1 },
            RemoteEntry { peer_id: "expired".to_owned(), priority: 2 },
            RemoteEntry { peer_id: "send-only".to_owned(), priority: 3 },
            RemoteEntry { peer_id: "disabled".to_owned(), priority: 4 },
            RemoteEntry { peer_id: "good".to_owned(), priority: 5 },
        ];
        let mut policies = BTreeMap::new();
        policies.insert("expired".to_owned(), make_policy("expired", PeerClass::FullyTrusted, Some(0), Some(now)));
        policies.insert("send-only".to_owned(), make_policy("send-only", PeerClass::SendOnly, Some(0), None));
        policies.insert("disabled".to_owned(), make_policy("disabled", PeerClass::AcceptSignedFrom, Some(0), None));
        policies.insert("good".to_owned(), make_policy("good", PeerClass::AcceptSignedFrom, Some(0), None));

        let mut disabled = BTreeSet::new();
        disabled.insert("disabled".to_owned());

        let planned = plan(req_id, &remotes, &policies, &disabled, None, now);
        prop_assert_eq!(planned.order, vec!["good".to_owned()]);
        prop_assert_eq!(
            planned.skipped,
            vec![
                ("no-pol".to_owned(), SkipReason::NoPolicy),
                ("expired".to_owned(), SkipReason::PolicyNotInForce),
                ("send-only".to_owned(), SkipReason::ClassForbidsQuery),
                ("disabled".to_owned(), SkipReason::Disabled),
            ]
        );
    }

    #[test]
    fn search_enforces_local_first_dedup_limit_and_per_peer_absence(
        req_bytes in any::<[u8; 32]>(),
        r1 in any::<[u8; 32]>(),
        r2 in any::<[u8; 32]>(),
        now in 10u64..1_000u64,
    ) {
        prop_assume!(r1 != r2);
        let req_id = RequestId(req_bytes);
        let remotes = vec![
            RemoteEntry { peer_id: "p1".to_owned(), priority: 1 },
            RemoteEntry { peer_id: "p2".to_owned(), priority: 2 },
            RemoteEntry { peer_id: "p3".to_owned(), priority: 3 },
        ];
        let mut policies = BTreeMap::new();
        for peer in ["p1", "p2", "p3"] {
            policies.insert(peer.to_owned(), make_policy(peer, PeerClass::FullyTrusted, Some(0), None));
        }
        let planned = plan(req_id, &remotes, &policies, &BTreeSet::new(), None, now);
        let mut search = Search::new(planned, 2, true, now.saturating_add(100));

        prop_assert_eq!(search.next(now), Err(SearchError::LocalNotFirst));

        let mut local_set = BTreeSet::new();
        local_set.insert(r1);
        prop_assert_eq!(search.record_local(Answer::Found(local_set.clone())), Ok(()));
        prop_assert_eq!(search.record_local(Answer::NotFound), Err(SearchError::LocalAlreadyAnswered));
        prop_assert_eq!(search.result_count(), 1);

        prop_assert_eq!(search.next(now), Ok(Next::Ask("p1".to_owned())));
        prop_assert_eq!(search.record_remote("p2", Answer::NotFound), Err(SearchError::NotAsked));
        // Duplicate result from p1 does not increment count past 1, but records p1 as a source.
        prop_assert_eq!(search.record_remote("p1", Answer::Found(local_set)), Ok(()));
        prop_assert_eq!(search.result_count(), 1);

        // p2 answers NotFound: recorded in absent_at, search continues to p3.
        prop_assert_eq!(search.next(now), Ok(Next::Ask("p2".to_owned())));
        prop_assert_eq!(search.record_remote("p2", Answer::NotFound), Ok(()));

        prop_assert_eq!(search.next(now), Ok(Next::Ask("p3".to_owned())));
        let mut p3_set = BTreeSet::new();
        p3_set.insert(r2);
        prop_assert_eq!(search.record_remote("p3", Answer::Found(p3_set)), Ok(()));
        prop_assert_eq!(search.result_count(), 2);
        prop_assert_eq!(search.remaining_remotes(), 0);

        prop_assert_eq!(search.next(now), Ok(Next::Stop(StopReason::LimitReached)));
        prop_assert!(search.is_stopped());

        let outcome = search.outcome();
        prop_assert_eq!(outcome.result_count(), 2);
        prop_assert!(outcome.is_stopped());
        prop_assert!(!outcome.has_gaps());
        prop_assert_eq!(outcome.absent_at, vec!["p2".to_owned()]);
        if let Some(sources) = outcome.results.get(&r1) {
            prop_assert!(sources.contains(&Source::Local));
            prop_assert!(sources.contains(&Source::Remote("p1".to_owned())));
        } else {
            prop_assert!(false);
        }
    }

    #[test]
    fn search_deadline_marks_pending_peer_failed_and_preserves_not_asked(
        req_bytes in any::<[u8; 32]>(),
        deadline in 50u64..5_000u64,
    ) {
        let req_id = RequestId(req_bytes);
        let remotes = vec![
            RemoteEntry { peer_id: "p1".to_owned(), priority: 1 },
            RemoteEntry { peer_id: "p2".to_owned(), priority: 2 },
        ];
        let mut policies = BTreeMap::new();
        policies.insert("p1".to_owned(), make_policy("p1", PeerClass::FullyTrusted, Some(0), None));
        policies.insert("p2".to_owned(), make_policy("p2", PeerClass::FullyTrusted, Some(0), None));
        let planned = plan(req_id, &remotes, &policies, &BTreeSet::new(), None, 10);

        let mut search = Search::new(planned, 5, true, deadline);
        prop_assert_eq!(search.record_local(Answer::NotFound), Ok(()));
        prop_assert_eq!(search.next(deadline.saturating_sub(1)), Ok(Next::Ask("p1".to_owned())));
        prop_assert_eq!(search.next(deadline), Ok(Next::Stop(StopReason::Deadline)));

        let outcome = search.outcome();
        prop_assert!(outcome.local_not_found);
        prop_assert_eq!(outcome.failed_at.clone(), vec!["p1".to_owned()]);
        prop_assert_eq!(outcome.not_asked.clone(), vec!["p2".to_owned()]);
        prop_assert!(outcome.pending.is_none());
        prop_assert!(outcome.has_gaps());
        prop_assert_eq!(outcome.stopped, Some(StopReason::Deadline));
    }
}

#[test]
fn skip_reason_and_stop_reason_labels_are_non_empty_and_distinct() {
    let skip_labels: BTreeSet<&str> = [
        SkipReason::NoPolicy,
        SkipReason::PolicyNotInForce,
        SkipReason::ClassForbidsQuery,
        SkipReason::Disabled,
        SkipReason::DuplicateEntry,
    ]
    .into_iter()
    .map(SkipReason::as_str)
    .collect();
    assert_eq!(skip_labels.len(), 5);
    assert!(skip_labels.iter().all(|s| !s.is_empty()));

    let stop_labels: BTreeSet<&str> = [
        StopReason::LimitReached,
        StopReason::Exhausted,
        StopReason::Deadline,
    ]
    .into_iter()
    .map(StopReason::as_str)
    .collect();
    assert_eq!(stop_labels.len(), 3);
    assert!(stop_labels.iter().all(|s| !s.is_empty()));
}

//! Property-based tests for `id_sync::federation::slices::b15_peer_priority` (Refs #10229, #9144, #9110).

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b15_peer_priority::{
    Answer, Next, Plan, RemoteEntry, RoutingAdvice, Search, SearchError, SkipReason, Source,
    StopReason, plan,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use id_sync::federation::slices::b31_peer_classes::{Operation, PeerClass, PeerPolicy};
use proptest::prelude::*;

fn arb_peer_class() -> impl Strategy<Value = PeerClass> {
    prop_oneof![
        Just(PeerClass::FullyTrusted),
        Just(PeerClass::AcceptSignedFrom),
        Just(PeerClass::SendOnly),
        Just(PeerClass::Unknown),
    ]
}

fn arb_peer_id() -> impl Strategy<Value = String> {
    (0u8..8).prop_map(|i| format!("peer-{i}"))
}

fn make_policy(
    peer_id: &str,
    class: PeerClass,
    valid_from: Option<u64>,
    expires_at: Option<u64>,
) -> PeerPolicy {
    let mut operations = BTreeSet::new();
    operations.insert(Operation::AcceptData);
    PeerPolicy {
        peer_id: peer_id.to_owned(),
        class,
        operations,
        relay_granted: false,
        scope: "default".to_owned(),
        policy_version: 1,
        valid_from,
        expires_at,
    }
}

proptest! {
    #[test]
    fn plan_partitions_all_remotes_and_orders_eligible_by_priority_and_position(
        req_bytes in any::<[u8; 32]>(),
        raw_remotes in prop::collection::vec((arb_peer_id(), 0u32..20), 0..16),
        policy_specs in prop::collection::vec(
            (arb_peer_id(), arb_peer_class(), prop::option::of(0u64..100), prop::option::of(50u64..200)),
            0..10
        ),
        disabled_list in prop::collection::vec(arb_peer_id(), 0..4),
        now in 0u64..250,
    ) {
        let remotes: Vec<RemoteEntry> = raw_remotes
            .into_iter()
            .map(|(peer_id, priority)| RemoteEntry { peer_id, priority })
            .collect();
        let mut policies = BTreeMap::new();
        for (pid, class, vf, exp) in policy_specs {
            policies.insert(pid.clone(), make_policy(&pid, class, vf, exp));
        }
        let disabled: BTreeSet<String> = disabled_list.into_iter().collect();

        let p = plan(RequestId(req_bytes), &remotes, &policies, &disabled, None, now);
        prop_assert_eq!(p.request_id, RequestId(req_bytes));
        prop_assert_eq!(p.eligible_count() + p.skipped_count(), remotes.len());
        prop_assert_eq!(p.is_empty(), p.order.is_empty());

        let order_set: BTreeSet<&String> = p.order.iter().collect();
        prop_assert_eq!(order_set.len(), p.order.len());

        // First occurrence map for verifying priority + position tie-break order.
        let mut first_pos: BTreeMap<&str, (u32, usize)> = BTreeMap::new();
        for (idx, entry) in remotes.iter().enumerate() {
            first_pos.entry(entry.peer_id.as_str()).or_insert((entry.priority, idx));
        }
        for pair in p.order.windows(2) {
            let left = first_pos.get(pair[0].as_str()).copied();
            let right = first_pos.get(pair[1].as_str()).copied();
            prop_assert!(left <= right);
        }

        // Duplicate entries must only appear in skipped with DuplicateEntry when peer is in order.
        for (pid, reason) in &p.skipped {
            if order_set.contains(pid) {
                prop_assert_eq!(*reason, SkipReason::DuplicateEntry);
            }
            prop_assert!(!reason.as_str().is_empty());
        }
    }

    #[test]
    fn routing_advice_demotes_down_peers_without_changing_eligibility_set(
        req_bytes in any::<[u8; 32]>(),
        raw_remotes in prop::collection::vec((arb_peer_id(), 0u32..15), 1..14),
        down_list in prop::collection::vec(arb_peer_id(), 0..5),
    ) {
        let remotes: Vec<RemoteEntry> = raw_remotes
            .into_iter()
            .map(|(peer_id, priority)| RemoteEntry { peer_id, priority })
            .collect();
        let mut policies = BTreeMap::new();
        for i in 0u8..8 {
            let pid = format!("peer-{i}");
            policies.insert(pid.clone(), make_policy(&pid, PeerClass::FullyTrusted, None, None));
        }
        let disabled = BTreeSet::new();
        let advice = RoutingAdvice {
            down: down_list.into_iter().collect(),
        };

        let base = plan(RequestId(req_bytes), &remotes, &policies, &disabled, None, 100);
        let advised = plan(RequestId(req_bytes), &remotes, &policies, &disabled, Some(&advice), 100);

        prop_assert_eq!(base.skipped, advised.skipped);
        let base_set: BTreeSet<&String> = base.order.iter().collect();
        let advised_set: BTreeSet<&String> = advised.order.iter().collect();
        prop_assert_eq!(base_set, advised_set);

        let expected_up: Vec<String> = base
            .order
            .iter()
            .filter(|pid| !advice.down.contains(*pid))
            .cloned()
            .collect();
        let expected_down: Vec<String> = base
            .order
            .iter()
            .filter(|pid| advice.down.contains(*pid))
            .cloned()
            .collect();
        let mut expected_order = expected_up;
        expected_order.extend(expected_down);
        prop_assert_eq!(advised.order, expected_order);
    }

    #[test]
    fn search_enforces_local_first_deduplicates_results_and_respects_limit(
        local_ids in prop::collection::btree_set(0u8..12, 0..5),
        remote_sets in prop::collection::vec(prop::collection::btree_set(0u8..12, 0..5), 1..6),
        limit in 1usize..6,
        stop_at_limit in any::<bool>(),
    ) {
        let order: Vec<String> = (0..remote_sets.len()).map(|i| format!("peer-{i}")).collect();
        let p = Plan {
            request_id: RequestId([7u8; 32]),
            order: order.clone(),
            skipped: Vec::new(),
        };
        let mut search = Search::new(p, limit, stop_at_limit, 1_000);

        // Local must answer before any remote step.
        prop_assert_eq!(search.next(10), Err(SearchError::LocalNotFirst));

        let local_res: BTreeSet<[u8; 32]> = local_ids.iter().map(|b| [*b; 32]).collect();
        let local_ans = if local_res.is_empty() {
            Answer::NotFound
        } else {
            Answer::Found(local_res.clone())
        };
        prop_assert_eq!(search.record_local(local_ans), Ok(()));
        prop_assert_eq!(
            search.record_local(Answer::NotFound),
            Err(SearchError::LocalAlreadyAnswered)
        );
        prop_assert_eq!(
            search.record_remote("unasked-peer", Answer::NotFound),
            Err(SearchError::NotAsked)
        );

        let mut expected_union: BTreeSet<[u8; 32]> = local_res;
        let mut asked = 0usize;
        loop {
            match search.next(10) {
                Ok(Next::Ask(peer)) => {
                    // Asking again before answering returns the same peer.
                    prop_assert_eq!(search.next(10), Ok(Next::Ask(peer.clone())));
                    prop_assert_eq!(
                        search.record_remote("wrong-peer", Answer::NotFound),
                        Err(SearchError::NotAsked)
                    );
                    let rset: BTreeSet<[u8; 32]> =
                        remote_sets[asked].iter().map(|b| [*b; 32]).collect();
                    expected_union.extend(rset.iter().copied());
                    let ans = if rset.is_empty() {
                        Answer::NotFound
                    } else {
                        Answer::Found(rset)
                    };
                    prop_assert_eq!(search.record_remote(&peer, ans), Ok(()));
                    asked += 1;
                }
                Ok(Next::Stop(reason)) => {
                    if stop_at_limit && expected_union.len() >= limit {
                        prop_assert_eq!(reason, StopReason::LimitReached);
                        prop_assert_eq!(reason.as_str(), "limit_reached");
                    } else {
                        prop_assert_eq!(reason, StopReason::Exhausted);
                        prop_assert_eq!(reason.as_str(), "exhausted");
                    }
                    break;
                }
                Err(err) => return Err(TestCaseError::fail(format!("unexpected error: {err:?}"))),
            }
        }

        let outcome = search.outcome();
        prop_assert!(outcome.is_stopped());
        prop_assert_eq!(outcome.result_count(), expected_union.len());
        prop_assert_eq!(search.result_count(), expected_union.len());
        for id in &expected_union {
            let sources = outcome.results.get(id);
            prop_assert!(sources.is_some_and(|s| !s.is_empty()));
        }
        if local_ids.is_empty() {
            prop_assert!(outcome.local_not_found);
        } else {
            prop_assert!(!outcome.local_not_found);
            for b in &local_ids {
                prop_assert!(
                    outcome
                        .results
                        .get(&[*b; 32])
                        .is_some_and(|s| s.contains(&Source::Local))
                );
            }
        }
    }

    #[test]
    fn search_deadline_fails_pending_peer_and_records_unasked_gaps(
        peer_count in 1usize..7,
        deadline in 50u64..500,
        overrun in 0u64..100,
    ) {
        let order: Vec<String> = (0..peer_count).map(|i| format!("peer-{i}")).collect();
        let p = Plan {
            request_id: RequestId([9u8; 32]),
            order: order.clone(),
            skipped: Vec::new(),
        };
        let mut search = Search::new(p, 10, true, deadline);
        prop_assert_eq!(search.record_local(Answer::NotFound), Ok(()));
        prop_assert_eq!(
            search.next(deadline.saturating_sub(1)),
            Ok(Next::Ask(order[0].clone()))
        );
        prop_assert_eq!(search.remaining_remotes(), peer_count - 1);

        let now = deadline.saturating_add(overrun);
        prop_assert_eq!(search.next(now), Ok(Next::Stop(StopReason::Deadline)));
        prop_assert_eq!(StopReason::Deadline.as_str(), "deadline");
        prop_assert!(search.is_stopped());

        let outcome = search.outcome();
        prop_assert_eq!(&outcome.stopped, &Some(StopReason::Deadline));
        prop_assert_eq!(&outcome.pending, &None);
        prop_assert_eq!(&outcome.failed_at, &vec![order[0].clone()]);
        prop_assert_eq!(&outcome.not_asked, &order[1..].to_vec());
        prop_assert!(outcome.has_gaps());
    }

    #[test]
    fn not_found_records_per_peer_absence_and_exhaustion_is_terminal(
        peer_count in 0usize..7,
        deadline in 100u64..1_000,
    ) {
        let order: Vec<String> = (0..peer_count).map(|i| format!("peer-{i}")).collect();
        let p = Plan {
            request_id: RequestId([11u8; 32]),
            order: order.clone(),
            skipped: Vec::new(),
        };
        let mut search = Search::new(p, 5, true, deadline);
        prop_assert_eq!(search.record_local(Answer::NotFound), Ok(()));

        for peer in &order {
            prop_assert_eq!(search.next(10), Ok(Next::Ask(peer.clone())));
            prop_assert_eq!(search.record_remote(peer, Answer::NotFound), Ok(()));
        }

        prop_assert_eq!(search.next(10), Ok(Next::Stop(StopReason::Exhausted)));
        prop_assert_eq!(search.next(10), Ok(Next::Stop(StopReason::Exhausted)));

        let outcome = search.outcome();
        prop_assert!(outcome.is_stopped());
        prop_assert!(!outcome.has_gaps());
        prop_assert!(outcome.local_not_found);
        prop_assert_eq!(&outcome.absent_at, &order);
        prop_assert!(outcome.failed_at.is_empty());
        prop_assert!(outcome.not_asked.is_empty());
        prop_assert_eq!(outcome.result_count(), 0);
    }
}

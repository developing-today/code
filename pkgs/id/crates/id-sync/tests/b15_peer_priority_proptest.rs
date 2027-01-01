//! Property-based tests for `b15_peer_priority` (Refs #10229, Refs #4406).

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b15_peer_priority::{
    Answer, Next, RemoteEntry, RoutingAdvice, Search, SearchError, SkipReason, Source, StopReason,
    plan,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use id_sync::federation::slices::b31_peer_classes::{PeerClass, PeerPolicy};
use proptest::prelude::*;

fn peer_id_strat() -> impl Strategy<Value = String> {
    (0u8..12u8).prop_map(|n| format!("peer-{n}"))
}

fn peer_class_strat() -> impl Strategy<Value = PeerClass> {
    prop_oneof![
        Just(PeerClass::FullyTrusted),
        Just(PeerClass::AcceptSignedFrom),
        Just(PeerClass::SendOnly),
        Just(PeerClass::Unknown),
    ]
}

fn make_policy(
    peer_id: &str,
    class: PeerClass,
    valid_from: Option<u64>,
    expires_at: Option<u64>,
) -> PeerPolicy {
    PeerPolicy {
        peer_id: String::from(peer_id),
        class,
        operations: BTreeSet::new(),
        relay_granted: false,
        scope: String::from("scope-a"),
        policy_version: 1,
        valid_from,
        expires_at,
    }
}

proptest! {
    #[test]
    fn plan_partitions_remotes_and_applies_routing_advice_without_dropping_peers(
        req_bytes in any::<[u8; 32]>(),
        raw_remotes in proptest::collection::vec((peer_id_strat(), 0u32..50u32), 0..=16),
        policy_specs in proptest::collection::btree_map(
            peer_id_strat(),
            (peer_class_strat(), any::<bool>()),
            0..=12,
        ),
        disabled in proptest::collection::btree_set(peer_id_strat(), 0..=6),
        down_set in proptest::collection::btree_set(peer_id_strat(), 0..=6),
    ) {
        let request_id = RequestId(req_bytes);
        let remotes: Vec<RemoteEntry> = raw_remotes
            .into_iter()
            .map(|(peer_id, priority)| RemoteEntry { peer_id, priority })
            .collect();

        let now = 100u64;
        let mut policies = BTreeMap::new();
        for (peer_id, (class, in_force)) in policy_specs {
            let expires_at = if in_force { Some(200) } else { Some(50) };
            policies.insert(peer_id.clone(), make_policy(&peer_id, class, Some(10), expires_at));
        }

        let base_plan = plan(request_id, &remotes, &policies, &disabled, None, now);
        prop_assert_eq!(base_plan.request_id, request_id);
        prop_assert_eq!(
            base_plan.eligible_count().saturating_add(base_plan.skipped_count()),
            remotes.len()
        );
        prop_assert_eq!(base_plan.is_empty(), base_plan.order.is_empty());

        let unique_order: BTreeSet<&String> = base_plan.order.iter().collect();
        prop_assert_eq!(unique_order.len(), base_plan.order.len());

        let advice = RoutingAdvice { down: down_set.clone() };
        let advised_plan = plan(request_id, &remotes, &policies, &disabled, Some(&advice), now);
        prop_assert_eq!(advised_plan.skipped, base_plan.skipped);

        let base_set: BTreeSet<&String> = base_plan.order.iter().collect();
        let advised_set: BTreeSet<&String> = advised_plan.order.iter().collect();
        prop_assert_eq!(base_set, advised_set);

        let mut seen_down = false;
        for peer in &advised_plan.order {
            if down_set.contains(peer) {
                seen_down = true;
            } else {
                prop_assert!(!seen_down, "healthy peer must precede down peer");
            }
        }
    }

    #[test]
    fn plan_skip_reasons_match_gating_rules(
        peer in peer_id_strat(),
        priority in 0u32..100u32,
        class in peer_class_strat(),
        has_policy in any::<bool>(),
        in_force in any::<bool>(),
        is_disabled in any::<bool>(),
    ) {
        let request_id = RequestId([7u8; 32]);
        let remotes = vec![
            RemoteEntry { peer_id: peer.clone(), priority },
            RemoteEntry { peer_id: peer.clone(), priority: priority.saturating_add(1) },
        ];
        let mut policies = BTreeMap::new();
        if has_policy {
            let expires_at = if in_force { Some(200) } else { Some(50) };
            policies.insert(peer.clone(), make_policy(&peer, class, Some(10), expires_at));
        }
        let mut disabled = BTreeSet::new();
        if is_disabled {
            disabled.insert(peer.clone());
        }

        let p = plan(request_id, &remotes, &policies, &disabled, None, 100);
        let expected_first = if !has_policy {
            Some(SkipReason::NoPolicy)
        } else if !in_force {
            Some(SkipReason::PolicyNotInForce)
        } else if !matches!(class, PeerClass::FullyTrusted | PeerClass::AcceptSignedFrom) {
            Some(SkipReason::ClassForbidsQuery)
        } else if is_disabled {
            Some(SkipReason::Disabled)
        } else {
            None
        };

        match expected_first {
            Some(reason) => {
                prop_assert!(p.is_empty());
                prop_assert_eq!(p.skipped.len(), 2);
                prop_assert_eq!(p.skipped.first().map(|(_, r)| *r), Some(reason));
                prop_assert_eq!(p.skipped.get(1).map(|(_, r)| *r), Some(SkipReason::DuplicateEntry));
            }
            None => {
                prop_assert_eq!(p.order, vec![peer]);
                prop_assert_eq!(p.skipped.len(), 1);
                prop_assert_eq!(p.skipped.first().map(|(_, r)| *r), Some(SkipReason::DuplicateEntry));
            }
        }
    }

    #[test]
    fn search_enforces_local_first_dedup_and_stop_conditions(
        limit in 1usize..=6,
        stop_at_limit in any::<bool>(),
        local_tags in proptest::collection::btree_set(0u8..12u8, 0..=4),
        remote_tags in proptest::collection::vec(
            proptest::collection::btree_set(0u8..12u8, 0..=4),
            0..=5,
        ),
    ) {
        let mut remotes = Vec::new();
        let mut policies = BTreeMap::new();
        for idx in 0..remote_tags.len() {
            let pid = format!("r-{idx}");
            let prio = u32::try_from(idx).unwrap_or(u32::MAX);
            remotes.push(RemoteEntry { peer_id: pid.clone(), priority: prio });
            policies.insert(
                pid.clone(),
                make_policy(&pid, PeerClass::FullyTrusted, None, None),
            );
        }

        let p = plan(RequestId([1u8; 32]), &remotes, &policies, &BTreeSet::new(), None, 10);
        let mut search = Search::new(p, limit, stop_at_limit, 100);

        prop_assert_eq!(search.next(10), Err(SearchError::LocalNotFirst));
        prop_assert_eq!(search.record_remote("r-0", Answer::NotFound), Err(SearchError::NotAsked));

        let local_ids: BTreeSet<[u8; 32]> = local_tags.iter().map(|&t| [t; 32]).collect();
        let local_ans = if local_ids.is_empty() {
            Answer::NotFound
        } else {
            Answer::Found(local_ids.clone())
        };
        prop_assert_eq!(search.record_local(local_ans), Ok(()));
        prop_assert_eq!(search.record_local(Answer::NotFound), Err(SearchError::LocalAlreadyAnswered));

        let mut step_idx = 0usize;
        let stop_reason = loop {
            match search.next(20) {
                Ok(Next::Ask(peer)) => {
                    prop_assert_eq!(search.next(20), Ok(Next::Ask(peer.clone())));
                    let ids: BTreeSet<[u8; 32]> = remote_tags
                        .get(step_idx)
                        .map(|s| s.iter().map(|&t| [t; 32]).collect())
                        .unwrap_or_default();
                    let ans = if ids.is_empty() {
                        Answer::NotFound
                    } else {
                        Answer::Found(ids)
                    };
                    prop_assert_eq!(search.record_remote(&peer, ans), Ok(()));
                    step_idx = step_idx.saturating_add(1);
                }
                Ok(Next::Stop(reason)) => break reason,
                Err(err) => {
                    prop_assert!(false, "unexpected search error: {err:?}");
                    return Ok(());
                }
            }
        };

        prop_assert!(search.is_stopped());
        let outcome = search.outcome();
        prop_assert!(outcome.is_stopped());
        prop_assert_eq!(outcome.stopped, Some(stop_reason));
        prop_assert_eq!(outcome.result_count(), search.result_count());
        prop_assert_eq!(outcome.local_not_found, local_ids.is_empty());

        if stop_at_limit && outcome.result_count() >= limit {
            prop_assert_eq!(stop_reason, StopReason::LimitReached);
        } else {
            prop_assert_eq!(stop_reason, StopReason::Exhausted);
            prop_assert!(!outcome.has_gaps());
        }

        for id in &local_ids {
            prop_assert!(
                outcome
                    .results
                    .get(id)
                    .is_some_and(|sources| sources.contains(&Source::Local))
            );
        }
    }

    #[test]
    fn search_deadline_marks_pending_remote_as_failed(
        now_at_deadline in 50u64..=100u64,
    ) {
        let remotes = vec![RemoteEntry {
            peer_id: String::from("r-0"),
            priority: 1,
        }];
        let mut policies = BTreeMap::new();
        policies.insert(
            String::from("r-0"),
            make_policy("r-0", PeerClass::AcceptSignedFrom, None, None),
        );
        let p = plan(RequestId([2u8; 32]), &remotes, &policies, &BTreeSet::new(), None, 10);
        let mut search = Search::new(p, 5, true, 50);
        prop_assert_eq!(search.record_local(Answer::NotFound), Ok(()));
        prop_assert_eq!(search.next(10), Ok(Next::Ask(String::from("r-0"))));
        prop_assert_eq!(search.next(now_at_deadline), Ok(Next::Stop(StopReason::Deadline)));

        let outcome = search.outcome();
        prop_assert_eq!(&outcome.failed_at, &vec![String::from("r-0")]);
        prop_assert!(outcome.has_gaps());
    }
}

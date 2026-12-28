//! Property-based tests for `federation::slices::b15_peer_priority` (#10229).
//!
//! Covers deterministic `plan` partitioning and priority/position ordering,
//! opt-in `RoutingAdvice` demotion without eligibility drift, `Search`
//! local-first enforcement, result deduplication, exhaustion, limit-reached,
//! and deadline-cutoff error paths.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b15_peer_priority::{
    Answer, Next, RemoteEntry, RoutingAdvice, Search, SearchError, SkipReason, Source, StopReason,
    plan,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use id_sync::federation::slices::b31_peer_classes::{Operation, PeerClass, PeerPolicy};
use proptest::prelude::*;

fn make_policy(
    peer_id: &str,
    class: PeerClass,
    valid_from: Option<u64>,
    expires_at: Option<u64>,
) -> PeerPolicy {
    let mut operations = BTreeSet::new();
    operations.insert(Operation::AcceptData);
    operations.insert(Operation::SendData);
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

fn arb_peer_name() -> impl Strategy<Value = String> {
    (0u8..8).prop_map(|i| format!("peer-{i}"))
}

fn arb_class() -> impl Strategy<Value = PeerClass> {
    prop_oneof![
        Just(PeerClass::FullyTrusted),
        Just(PeerClass::AcceptSignedFrom),
        Just(PeerClass::SendOnly),
        Just(PeerClass::Unknown),
    ]
}

fn arb_result_id() -> impl Strategy<Value = [u8; 32]> {
    (0u8..10).prop_map(|b| [b; 32])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn plan_partitions_remotes_and_orders_by_priority_then_position(
        raw_remotes in prop::collection::vec((arb_peer_name(), 0u32..10), 0..=12),
        policy_specs in prop::collection::vec((arb_peer_name(), arb_class(), any::<bool>()), 0..=8),
        disabled_peers in prop::collection::btree_set(arb_peer_name(), 0..=3),
    ) {
        let now = 500u64;
        let remotes: Vec<RemoteEntry> = raw_remotes
            .into_iter()
            .map(|(peer_id, priority)| RemoteEntry { peer_id, priority })
            .collect();

        let mut policies = BTreeMap::new();
        for (peer_id, class, expired) in policy_specs {
            let expires_at = if expired { Some(now) } else { Some(now + 100) };
            policies.insert(
                peer_id.clone(),
                make_policy(&peer_id, class, Some(0), expires_at),
            );
        }

        let req_id = RequestId([7u8; 32]);
        let p1 = plan(req_id, &remotes, &policies, &disabled_peers, None, now);
        let p2 = plan(req_id, &remotes, &policies, &disabled_peers, None, now);
        prop_assert_eq!(&p1, &p2);
        prop_assert_eq!(p1.eligible_count() + p1.skipped_count(), remotes.len());
        prop_assert_eq!(p1.is_empty(), p1.order.is_empty());

        // Eligible order contains no duplicates.
        let unique_order: BTreeSet<&str> = p1.order.iter().map(String::as_str).collect();
        prop_assert_eq!(unique_order.len(), p1.order.len());

        // First-seen priority map for eligible peers must be non-decreasing.
        let mut first_entry: BTreeMap<&str, (u32, usize)> = BTreeMap::new();
        for (pos, entry) in remotes.iter().enumerate() {
            first_entry.entry(entry.peer_id.as_str()).or_insert((entry.priority, pos));
        }
        let keys: Vec<(u32, usize)> = p1
            .order
            .iter()
            .map(|peer| first_entry[peer.as_str()])
            .collect();
        for pair in keys.windows(2) {
            prop_assert!(pair[0] <= pair[1]);
        }

        // SkipReason labels are always non-empty.
        for (_, reason) in &p1.skipped {
            prop_assert!(!reason.as_str().is_empty());
        }
    }

    #[test]
    fn routing_advice_demotes_down_peers_without_changing_eligibility(
        priorities in prop::collection::vec(0u32..5, 1..=8),
        down_flags in prop::collection::vec(any::<bool>(), 1..=8),
    ) {
        let count = priorities.len().min(down_flags.len());
        let mut remotes = Vec::with_capacity(count);
        let mut policies = BTreeMap::new();
        let mut down = BTreeSet::new();

        for i in 0..count {
            let peer_id = format!("p{i}");
            remotes.push(RemoteEntry {
                peer_id: peer_id.clone(),
                priority: priorities[i],
            });
            policies.insert(
                peer_id.clone(),
                make_policy(&peer_id, PeerClass::FullyTrusted, Some(0), Some(1000)),
            );
            if down_flags[i] {
                down.insert(peer_id);
            }
        }

        let req_id = RequestId([9u8; 32]);
        let disabled = BTreeSet::new();
        let base = plan(req_id, &remotes, &policies, &disabled, None, 100);
        let advice = RoutingAdvice { down: down.clone() };
        let routed = plan(req_id, &remotes, &policies, &disabled, Some(&advice), 100);

        prop_assert_eq!(base.skipped, routed.skipped);
        let base_set: BTreeSet<&str> = base.order.iter().map(String::as_str).collect();
        let routed_set: BTreeSet<&str> = routed.order.iter().map(String::as_str).collect();
        prop_assert_eq!(base_set, routed_set);

        // Once a down peer appears in routed.order, all subsequent peers must also be down.
        let mut seen_down = false;
        for peer in &routed.order {
            let is_down = down.contains(peer);
            if seen_down {
                prop_assert!(is_down);
            }
            if is_down {
                seen_down = true;
            }
        }
    }

    #[test]
    fn search_enforces_local_first_deduplicates_and_partitions_peers(
        local_ids in prop::collection::btree_set(arb_result_id(), 0..=4),
        remote_answers in prop::collection::vec(
            prop_oneof![
                prop::collection::btree_set(arb_result_id(), 1..=3).prop_map(Answer::Found),
                Just(Answer::NotFound),
                Just(Answer::Failed),
            ],
            1..=6,
        ),
    ) {
        let mut remotes = Vec::new();
        let mut policies = BTreeMap::new();
        for i in 0..remote_answers.len() {
            let peer_id = format!("r{i}");
            remotes.push(RemoteEntry {
                peer_id: peer_id.clone(),
                priority: i as u32,
            });
            policies.insert(
                peer_id.clone(),
                make_policy(&peer_id, PeerClass::AcceptSignedFrom, None, None),
            );
        }

        let p = plan(
            RequestId([1u8; 32]),
            &remotes,
            &policies,
            &BTreeSet::new(),
            None,
            10,
        );
        let mut search = Search::new(p.clone(), 100, false, 1_000);

        // Local must answer before next() or record_remote().
        prop_assert_eq!(search.next(10), Err(SearchError::LocalNotFirst));
        prop_assert_eq!(
            search.record_remote("r0", Answer::NotFound),
            Err(SearchError::NotAsked)
        );

        let local_ans = if local_ids.is_empty() {
            Answer::NotFound
        } else {
            Answer::Found(local_ids.clone())
        };
        prop_assert_eq!(search.record_local(local_ans), Ok(()));
        prop_assert_eq!(
            search.record_local(Answer::NotFound),
            Err(SearchError::LocalAlreadyAnswered)
        );

        let mut expected_union = local_ids;
        let mut expected_absent = Vec::new();
        let mut expected_failed = Vec::new();

        for (i, ans) in remote_answers.iter().enumerate() {
            let step = search.next(10 + i as u64).unwrap();
            let expected_peer = format!("r{i}");
            prop_assert_eq!(step, Next::Ask(expected_peer.clone()));

            // Asking again before answering returns the same peer.
            prop_assert_eq!(
                search.next(10 + i as u64).unwrap(),
                Next::Ask(expected_peer.clone())
            );
            // Wrong peer is rejected.
            prop_assert_eq!(
                search.record_remote("wrong-peer", Answer::NotFound),
                Err(SearchError::NotAsked)
            );

            match ans {
                Answer::Found(ids) => expected_union.extend(ids.iter().copied()),
                Answer::NotFound => expected_absent.push(expected_peer.clone()),
                Answer::Failed => expected_failed.push(expected_peer.clone()),
            }
            prop_assert_eq!(search.record_remote(&expected_peer, ans.clone()), Ok(()));
        }

        prop_assert_eq!(
            search.next(500).unwrap(),
            Next::Stop(StopReason::Exhausted)
        );
        prop_assert!(search.is_stopped());
        prop_assert_eq!(search.remaining_remotes(), 0);
        prop_assert_eq!(search.result_count(), expected_union.len());

        let outcome = search.outcome();
        prop_assert!(outcome.is_stopped());
        prop_assert_eq!(outcome.stopped, Some(StopReason::Exhausted));
        prop_assert_eq!(outcome.result_count(), expected_union.len());
        prop_assert_eq!(outcome.absent_at.clone(), expected_absent);
        prop_assert_eq!(outcome.failed_at.clone(), expected_failed);
        prop_assert!(outcome.pending.is_none());
        prop_assert!(outcome.not_asked.is_empty());
        prop_assert_eq!(outcome.has_gaps(), !outcome.failed_at.is_empty());

        for id in &expected_union {
            let sources = outcome.results.get(id).unwrap();
            prop_assert!(!sources.is_empty());
            if sources.contains(&Source::Local) {
                prop_assert!(!outcome.local_not_found);
            }
        }
    }

    #[test]
    fn search_stops_at_limit_or_deadline_and_marks_pending_failed(
        peer_count in 2usize..=6,
        limit in 1usize..=3,
        deadline in 50u64..500,
    ) {
        let mut remotes = Vec::new();
        let mut policies = BTreeMap::new();
        for i in 0..peer_count {
            let peer_id = format!("p{i}");
            remotes.push(RemoteEntry {
                peer_id: peer_id.clone(),
                priority: i as u32,
            });
            policies.insert(
                peer_id.clone(),
                make_policy(&peer_id, PeerClass::FullyTrusted, None, None),
            );
        }
        let p = plan(
            RequestId([2u8; 32]),
            &remotes,
            &policies,
            &BTreeSet::new(),
            None,
            0,
        );

        // 1) LimitReached immediately after local meets limit.
        let mut local_full = Search::new(p.clone(), limit, true, deadline);
        let ids: BTreeSet<[u8; 32]> = (0..limit).map(|i| [i as u8; 32]).collect();
        local_full.record_local(Answer::Found(ids)).unwrap();
        prop_assert_eq!(
            local_full.next(10).unwrap(),
            Next::Stop(StopReason::LimitReached)
        );
        prop_assert_eq!(StopReason::LimitReached.as_str(), "limit_reached");
        prop_assert_eq!(local_full.remaining_remotes(), peer_count);
        let out_limit = local_full.outcome();
        prop_assert_eq!(out_limit.not_asked.len(), peer_count);
        prop_assert!(out_limit.has_gaps());

        // 2) Deadline while first remote is pending marks it failed.
        let mut timed_out = Search::new(p, limit + 10, true, deadline);
        timed_out.record_local(Answer::NotFound).unwrap();
        prop_assert_eq!(timed_out.next(deadline - 1).unwrap(), Next::Ask("p0".to_owned()));
        prop_assert_eq!(
            timed_out.next(deadline).unwrap(),
            Next::Stop(StopReason::Deadline)
        );
        prop_assert_eq!(StopReason::Deadline.as_str(), "deadline");
        let out_deadline = timed_out.outcome();
        prop_assert!(out_deadline.pending.is_none());
        prop_assert_eq!(out_deadline.failed_at.clone(), vec!["p0".to_owned()]);
        prop_assert_eq!(out_deadline.not_asked.len(), peer_count - 1);
        prop_assert!(out_deadline.has_gaps());
        prop_assert_eq!(SkipReason::Disabled.as_str(), "disabled");
    }
}

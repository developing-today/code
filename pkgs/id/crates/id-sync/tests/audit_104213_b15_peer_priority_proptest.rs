#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `federation::slices::b15_peer_priority` (Run 150).
//!
//! Covers deterministic priority/position ordering, eligibility gating and
//! `SkipReason` classification, opt-in `RoutingAdvice` demotion without
//! altering eligibility, local-first enforcement in `Search`, cross-source
//! result deduplication, and deadline/limit/exhaustion stop semantics.

#[allow(dead_code)]
mod slices {
    #[path = "../../src/federation/slices/b20_request_identity.rs"]
    pub mod b20_request_identity;
    #[path = "../../src/federation/slices/b31_peer_classes.rs"]
    pub mod b31_peer_classes;
    #[path = "../../src/federation/slices/b15_peer_priority.rs"]
    pub mod b15_peer_priority;
}

use std::collections::{BTreeMap, BTreeSet};

use proptest::prelude::*;
use slices::b15_peer_priority::{
    Answer, Next, RemoteEntry, RoutingAdvice, Search, SearchError, SkipReason, Source, StopReason,
    plan,
};
use slices::b20_request_identity::RequestId;
use slices::b31_peer_classes::{PeerClass, PeerPolicy};

fn peer_class_strategy() -> impl Strategy<Value = PeerClass> {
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
        peer_id: peer_id.to_owned(),
        class,
        operations: BTreeSet::new(),
        relay_granted: false,
        scope: "default".to_owned(),
        policy_version: 1,
        valid_from,
        expires_at,
    }
}

fn query_allowed_class(class: PeerClass) -> bool {
    matches!(class, PeerClass::FullyTrusted | PeerClass::AcceptSignedFrom)
}

proptest! {
    #[test]
    fn plan_partitions_remotes_deterministically_and_sorts_by_priority_then_position(
        req_bytes in any::<[u8; 32]>(),
        raw_entries in prop::collection::vec((0u8..8u8, 0u32..10u32), 0..=14),
        policy_specs in prop::collection::vec(
            (0u8..8u8, peer_class_strategy(), any::<bool>(), any::<bool>()),
            0..=8
        ),
        disabled_ids in prop::collection::vec(0u8..8u8, 0..=4),
        now in 100u64..=500u64,
    ) {
        let remotes: Vec<RemoteEntry> = raw_entries
            .iter()
            .map(|(id, prio)| RemoteEntry {
                peer_id: format!("peer-{id}"),
                priority: *prio,
            })
            .collect();

        let mut policies: BTreeMap<String, PeerPolicy> = BTreeMap::new();
        for (id, class, in_force, bounded) in policy_specs {
            let peer = format!("peer-{id}");
            let (valid_from, expires_at) = if in_force {
                if bounded {
                    (Some(now.saturating_sub(10)), Some(now.saturating_add(10)))
                } else {
                    (None, None)
                }
            } else {
                (Some(now.saturating_add(5)), Some(now.saturating_add(20)))
            };
            policies.insert(peer.clone(), make_policy(&peer, class, valid_from, expires_at));
        }

        let disabled: BTreeSet<String> = disabled_ids.into_iter().map(|id| format!("peer-{id}")).collect();
        let req_id = RequestId(req_bytes);

        let p1 = plan(req_id, &remotes, &policies, &disabled, None, now);
        let p2 = plan(req_id, &remotes, &policies, &disabled, None, now);
        prop_assert_eq!(&p1, &p2);
        prop_assert_eq!(p1.eligible_count() + p1.skipped_count(), remotes.len());
        prop_assert_eq!(p1.is_empty(), p1.order.is_empty());

        let unique_order: BTreeSet<&String> = p1.order.iter().collect();
        prop_assert_eq!(unique_order.len(), p1.order.len());

        // Verify priority + first-position ordering on eligible remotes.
        let mut first_entry: BTreeMap<String, (u32, usize)> = BTreeMap::new();
        for (pos, entry) in remotes.iter().enumerate() {
            first_entry.entry(entry.peer_id.clone()).or_insert((entry.priority, pos));
        }
        for win in p1.order.windows(2) {
            prop_assert!(first_entry[&win[0]] < first_entry[&win[1]]);
        }

        // Verify exact SkipReason classification for every skipped entry.
        let mut seen = BTreeSet::new();
        let mut expected_skipped = Vec::new();
        for entry in &remotes {
            let reason = if seen.insert(entry.peer_id.clone()) {
                match policies.get(&entry.peer_id) {
                    None => Some(SkipReason::NoPolicy),
                    Some(pol) if !pol.in_force_at(now) => Some(SkipReason::PolicyNotInForce),
                    Some(pol) if !query_allowed_class(pol.class) => Some(SkipReason::ClassForbidsQuery),
                    Some(_) if disabled.contains(&entry.peer_id) => Some(SkipReason::Disabled),
                    Some(_) => None,
                }
            } else {
                Some(SkipReason::DuplicateEntry)
            };
            if let Some(r) = reason {
                expected_skipped.push((entry.peer_id.clone(), r));
            }
        }
        prop_assert_eq!(p1.skipped, expected_skipped);
    }

    #[test]
    fn routing_advice_demotes_down_peers_without_changing_eligibility(
        req_bytes in any::<[u8; 32]>(),
        raw_entries in prop::collection::vec((0u8..8u8, 0u32..10u32), 1..=12),
        down_ids in prop::collection::vec(0u8..8u8, 0..=5),
    ) {
        let remotes: Vec<RemoteEntry> = raw_entries
            .into_iter()
            .map(|(id, prio)| RemoteEntry {
                peer_id: format!("peer-{id}"),
                priority: prio,
            })
            .collect();
        let mut policies = BTreeMap::new();
        for id in 0u8..8u8 {
            let peer = format!("peer-{id}");
            policies.insert(
                peer.clone(),
                make_policy(&peer, PeerClass::FullyTrusted, None, None),
            );
        }
        let disabled = BTreeSet::new();
        let advice = RoutingAdvice {
            down: down_ids.into_iter().map(|id| format!("peer-{id}")).collect(),
        };

        let base = plan(RequestId(req_bytes), &remotes, &policies, &disabled, None, 100);
        let advised = plan(
            RequestId(req_bytes),
            &remotes,
            &policies,
            &disabled,
            Some(&advice),
            100,
        );

        let base_set: BTreeSet<&String> = base.order.iter().collect();
        let advised_set: BTreeSet<&String> = advised.order.iter().collect();
        prop_assert_eq!(base_set, advised_set);
        prop_assert_eq!(base.skipped, advised.skipped);

        let expected_up: Vec<String> = base
            .order
            .iter()
            .filter(|p| !advice.down.contains(*p))
            .cloned()
            .collect();
        let expected_down: Vec<String> = base
            .order
            .iter()
            .filter(|p| advice.down.contains(*p))
            .cloned()
            .collect();
        let mut expected_order = expected_up;
        expected_order.extend(expected_down);
        prop_assert_eq!(advised.order, expected_order);
    }

    #[test]
    fn search_enforces_local_first_dedup_and_stop_reasons(
        peer_count in 1usize..=6usize,
        local_hits in prop::collection::vec(0u8..12u8, 0..=4),
        remote_specs in prop::collection::vec((0u8..3u8, prop::collection::vec(0u8..12u8, 0..=4)), 6..=6),
        limit in 1usize..=6usize,
        stop_at_limit in any::<bool>(),
    ) {
        let mut policies = BTreeMap::new();
        let mut remotes = Vec::new();
        for idx in 0..peer_count {
            let peer = format!("r-{idx}");
            remotes.push(RemoteEntry {
                peer_id: peer.clone(),
                priority: u32::try_from(idx).unwrap(),
            });
            policies.insert(
                peer.clone(),
                make_policy(&peer, PeerClass::AcceptSignedFrom, None, None),
            );
        }
        let p = plan(RequestId([3u8; 32]), &remotes, &policies, &BTreeSet::new(), None, 50);
        let mut search = Search::new(p, limit, stop_at_limit, 1_000);

        // Local must come first; unsolicited remote fails.
        prop_assert_eq!(search.next(10), Err(SearchError::LocalNotFirst));
        prop_assert_eq!(
            search.record_remote("r-0", Answer::NotFound),
            Err(SearchError::NotAsked)
        );

        let local_ans = if local_hits.is_empty() {
            Answer::NotFound
        } else {
            Answer::Found(local_hits.iter().map(|b| [*b; 32]).collect())
        };
        prop_assert_eq!(search.record_local(local_ans.clone()), Ok(()));
        prop_assert_eq!(
            search.record_local(Answer::NotFound),
            Err(SearchError::LocalAlreadyAnswered)
        );

        let mut step = 0usize;
        let stop_reason = loop {
            match search.next(100 + u64::try_from(step).unwrap()).unwrap() {
                Next::Ask(peer) => {
                    // Repeated next() before answer keeps asking the same peer.
                    prop_assert_eq!(
                        search.next(100 + u64::try_from(step).unwrap()),
                        Ok(Next::Ask(peer.clone()))
                    );
                    prop_assert_eq!(
                        search.record_remote("wrong-peer", Answer::NotFound),
                        Err(SearchError::NotAsked)
                    );
                    let (kind, hits) = &remote_specs[step];
                    let ans = match kind {
                        0 => Answer::Found(hits.iter().map(|b| [*b; 32]).collect()),
                        1 => Answer::NotFound,
                        _ => Answer::Failed,
                    };
                    prop_assert_eq!(search.record_remote(&peer, ans), Ok(()));
                    step += 1;
                }
                Next::Stop(reason) => break reason,
            }
        };

        prop_assert!(search.is_stopped());
        let outcome = search.outcome();
        prop_assert!(outcome.is_stopped());
        prop_assert_eq!(outcome.stopped, Some(stop_reason));
        prop_assert_eq!(outcome.result_count(), search.result_count());
        prop_assert_eq!(outcome.local_not_found, local_ans == Answer::NotFound);

        for sources in outcome.results.values() {
            prop_assert!(!sources.is_empty());
        }
        if stop_at_limit && outcome.result_count() >= limit {
            prop_assert_eq!(stop_reason, StopReason::LimitReached);
        } else {
            prop_assert_eq!(stop_reason, StopReason::Exhausted);
            prop_assert!(outcome.not_asked.is_empty());
            prop_assert!(outcome.pending.is_none());
        }
    }

    #[test]
    fn deadline_marks_pending_peer_failed_and_preserves_unasked_peers(
        peer_count in 2usize..=6usize,
        deadline in 10u64..=500u64,
        overrun in 0u64..=100u64,
    ) {
        let mut policies = BTreeMap::new();
        let mut remotes = Vec::new();
        for idx in 0..peer_count {
            let peer = format!("d-{idx}");
            remotes.push(RemoteEntry {
                peer_id: peer.clone(),
                priority: u32::try_from(idx).unwrap(),
            });
            policies.insert(
                peer.clone(),
                make_policy(&peer, PeerClass::FullyTrusted, None, None),
            );
        }
        let p = plan(RequestId([9u8; 32]), &remotes, &policies, &BTreeSet::new(), None, 0);
        let mut search = Search::new(p, 10, true, deadline);
        prop_assert_eq!(search.record_local(Answer::NotFound), Ok(()));

        let first = search.next(deadline - 1).unwrap();
        prop_assert_eq!(first, Next::Ask("d-0".to_owned()));
        prop_assert_eq!(search.remaining_remotes(), peer_count - 1);

        let stopped = search.next(deadline.saturating_add(overrun)).unwrap();
        prop_assert_eq!(stopped, Next::Stop(StopReason::Deadline));
        let outcome = search.outcome();
        prop_assert!(outcome.has_gaps());
        prop_assert_eq!(outcome.failed_at, vec!["d-0".to_owned()]);
        prop_assert_eq!(outcome.pending, None);
        prop_assert_eq!(outcome.not_asked.len(), peer_count - 1);
    }
}

#[test]
fn skip_and_stop_reason_labels_are_unique_non_empty() {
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
    assert!(Source::Local < Source::Remote("a".to_owned()));
}

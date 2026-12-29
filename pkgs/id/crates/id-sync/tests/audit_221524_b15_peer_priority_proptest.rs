//! Property-based tests for `id_sync::federation::slices::b15_peer_priority`.
//!
//! Covers deterministic priority/position ordering, policy/class/disabled/duplicate
//! eligibility gating, opt-in routing advice deprioritization without membership
//! mutation, local-first search sequencing, cross-source deduplication toward
//! limits, deadline accounting for in-flight remotes, and exhaustion/not-found
//! gap reporting.
//!
//! Refs #10229, #9110, #9144.

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b15_peer_priority::{
    Answer, Next, PeerId, RemoteEntry, ResultId, RoutingAdvice, Search, SearchError, SkipReason,
    Source, StopReason, plan,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use id_sync::federation::slices::b31_peer_classes::{Operation, PeerClass, PeerPolicy};
use proptest::prelude::*;

fn peer_id(idx: u8) -> PeerId {
    format!("peer-{idx:02}")
}

fn make_policy(
    peer: &str,
    class: PeerClass,
    valid_from: Option<u64>,
    expires_at: Option<u64>,
) -> PeerPolicy {
    PeerPolicy {
        peer_id: peer.to_owned(),
        class,
        operations: BTreeSet::from([Operation::QueryRelay]),
        relay_granted: false,
        scope: String::from("sync/audit"),
        policy_version: 1,
        valid_from,
        expires_at,
    }
}

fn arb_class() -> impl Strategy<Value = PeerClass> {
    prop_oneof![
        Just(PeerClass::FullyTrusted),
        Just(PeerClass::AcceptSignedFrom),
        Just(PeerClass::SendOnly),
        Just(PeerClass::Unknown),
    ]
}

fn arb_remotes() -> impl Strategy<Value = Vec<RemoteEntry>> {
    prop::collection::vec((0u8..10u8, 0u32..40u32), 0..20).prop_map(|items| {
        items
            .into_iter()
            .map(|(i, priority)| RemoteEntry {
                peer_id: peer_id(i),
                priority,
            })
            .collect()
    })
}

fn arb_result_set() -> impl Strategy<Value = BTreeSet<ResultId>> {
    prop::collection::btree_set(0u8..10u8, 0..5)
        .prop_map(|s| s.into_iter().map(|b| [b; 32]).collect())
}

proptest! {
    #[test]
    fn plan_partition_uniqueness_and_deterministic_priority_tiebreak(
        req_byte in any::<u8>(),
        remotes in arb_remotes(),
        classes in prop::collection::vec(arb_class(), 10..=10),
        disabled_mask in any::<u16>(),
        now in 0u64..1000u64,
    ) {
        let mut policies = BTreeMap::new();
        let mut disabled = BTreeSet::new();
        for (i, class) in classes.iter().enumerate() {
            let p = peer_id(i as u8);
            if i < 9 {
                let valid_from = if i == 8 { Some(500) } else { None };
                let expires_at = if i == 7 { Some(300) } else { None };
                policies.insert(p.clone(), make_policy(&p, *class, valid_from, expires_at));
            }
            if (disabled_mask & (1u16 << i)) != 0 {
                disabled.insert(p);
            }
        }

        let rid = RequestId([req_byte; 32]);
        let p1 = plan(rid, &remotes, &policies, &disabled, None, now);
        let p2 = plan(rid, &remotes, &policies, &disabled, None, now);

        prop_assert_eq!(&p1, &p2);
        prop_assert_eq!(p1.request_id, rid);
        prop_assert_eq!(p1.eligible_count() + p1.skipped_count(), remotes.len());
        prop_assert_eq!(p1.is_empty(), p1.order.is_empty());

        let unique_order: BTreeSet<&PeerId> = p1.order.iter().collect();
        prop_assert_eq!(unique_order.len(), p1.order.len());

        // Map first occurrence (priority, pos) for each eligible peer and verify monotonic order.
        let mut first_key: BTreeMap<&str, (u32, usize)> = BTreeMap::new();
        for (pos, entry) in remotes.iter().enumerate() {
            first_key
                .entry(entry.peer_id.as_str())
                .or_insert((entry.priority, pos));
        }
        for pair in p1.order.windows(2) {
            let k0 = first_key.get(pair[0].as_str()).copied();
            let k1 = first_key.get(pair[1].as_str()).copied();
            prop_assert!(k0 < k1);
        }

        // Every skipped reason has a non-empty snake_case label.
        for (_, reason) in &p1.skipped {
            prop_assert!(!reason.as_str().is_empty());
        }
    }

    #[test]
    fn routing_advice_deprioritizes_down_peers_without_changing_membership(
        remotes in arb_remotes(),
        down_mask in any::<u16>(),
    ) {
        let mut policies = BTreeMap::new();
        let disabled = BTreeSet::new();
        let mut advice = RoutingAdvice::default();
        for i in 0u8..10u8 {
            let p = peer_id(i);
            policies.insert(
                p.clone(),
                make_policy(&p, PeerClass::FullyTrusted, None, None),
            );
            if (down_mask & (1u16 << i)) != 0 {
                advice.down.insert(p);
            }
        }

        let rid = RequestId([7u8; 32]);
        let baseline = plan(rid, &remotes, &policies, &disabled, None, 100);
        let advised = plan(rid, &remotes, &policies, &disabled, Some(&advice), 100);

        // Advice never adds or removes eligible peers and never alters skipped entries.
        let base_set: BTreeSet<&PeerId> = baseline.order.iter().collect();
        let adv_set: BTreeSet<&PeerId> = advised.order.iter().collect();
        prop_assert_eq!(base_set, adv_set);
        prop_assert_eq!(&baseline.skipped, &advised.skipped);

        // Once a down peer appears in advised order, all subsequent peers must also be down.
        let mut seen_down = false;
        for peer in &advised.order {
            let is_down = advice.down.contains(peer);
            if seen_down {
                prop_assert!(is_down);
            }
            if is_down {
                seen_down = true;
            }
        }
    }

    #[test]
    fn search_local_first_dedup_and_limit_stop(
        local_ids in arb_result_set(),
        remote_ids in prop::collection::vec(arb_result_set(), 1..5),
        limit in 1usize..8usize,
    ) {
        let mut policies = BTreeMap::new();
        let mut entries = Vec::new();
        for (i, _) in remote_ids.iter().enumerate() {
            let p = peer_id(i as u8);
            policies.insert(
                p.clone(),
                make_policy(&p, PeerClass::AcceptSignedFrom, None, None),
            );
            entries.push(RemoteEntry {
                peer_id: p,
                priority: i as u32,
            });
        }
        let p = plan(
            RequestId([1u8; 32]),
            &entries,
            &policies,
            &BTreeSet::new(),
            None,
            10,
        );
        let mut search = Search::new(p, limit, true, 1_000);

        // Must refuse next() before local answer.
        prop_assert_eq!(search.next(10), Err(SearchError::LocalNotFirst));
        prop_assert_eq!(
            search.record_remote("peer-00", Answer::NotFound),
            Err(SearchError::NotAsked)
        );

        prop_assert_eq!(search.record_local(Answer::Found(local_ids.clone())), Ok(()));
        prop_assert_eq!(
            search.record_local(Answer::NotFound),
            Err(SearchError::LocalAlreadyAnswered)
        );

        let mut expected_union = local_ids;
        for ids in &remote_ids {
            match search.next(20) {
                Ok(Next::Stop(StopReason::LimitReached)) => {
                    prop_assert!(expected_union.len() >= limit);
                    break;
                }
                Ok(Next::Ask(peer)) => {
                    prop_assert_eq!(
                        search.record_remote("wrong-peer", Answer::NotFound),
                        Err(SearchError::NotAsked)
                    );
                    prop_assert_eq!(search.record_remote(&peer, Answer::Found(ids.clone())), Ok(()));
                    for id in ids {
                        expected_union.insert(*id);
                    }
                }
                Ok(Next::Stop(other)) => {
                    return Err(TestCaseError::fail(format!(
                        "unexpected stop reason: {}",
                        other.as_str()
                    )));
                }
                Err(e) => return Err(TestCaseError::fail(format!("unexpected error: {e:?}"))),
            }
        }

        let outcome = search.outcome();
        prop_assert_eq!(outcome.result_count(), expected_union.len());
        prop_assert_eq!(search.result_count(), expected_union.len());
        prop_assert!(!outcome.local_not_found);
        for (id, sources) in &outcome.results {
            prop_assert!(!sources.is_empty());
            prop_assert!(expected_union.contains(id));
            prop_assert!(sources.iter().all(|src| matches!(src, Source::Local | Source::Remote(_))));
        }
    }

    #[test]
    fn search_deadline_marks_inflight_failed_and_stops_idempotently(
        peer_count in 1usize..6usize,
        deadline in 10u64..500u64,
        overshoot in 0u64..100u64,
    ) {
        let mut policies = BTreeMap::new();
        let mut entries = Vec::new();
        for i in 0..peer_count {
            let p = peer_id(i as u8);
            policies.insert(
                p.clone(),
                make_policy(&p, PeerClass::FullyTrusted, None, None),
            );
            entries.push(RemoteEntry {
                peer_id: p,
                priority: i as u32,
            });
        }
        let p = plan(
            RequestId([2u8; 32]),
            &entries,
            &policies,
            &BTreeSet::new(),
            None,
            0,
        );
        let mut search = Search::new(p, 100, true, deadline);
        prop_assert_eq!(search.record_local(Answer::NotFound), Ok(()));

        // Dispatch first remote before deadline.
        let first = match search.next(deadline - 1) {
            Ok(Next::Ask(peer)) => peer,
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected Ask before deadline, got {other:?}"
                )));
            }
        };
        // Calling next() again before deadline repeats the in-flight peer.
        prop_assert_eq!(search.next(deadline - 1), Ok(Next::Ask(first.clone())));

        // Advancing to or past deadline stops with Deadline and records in-flight peer as failed.
        let now_after = deadline.saturating_add(overshoot);
        prop_assert_eq!(search.next(now_after), Ok(Next::Stop(StopReason::Deadline)));
        prop_assert_eq!(search.next(now_after), Ok(Next::Stop(StopReason::Deadline)));
        prop_assert!(search.is_stopped());

        let outcome = search.outcome();
        prop_assert!(outcome.is_stopped());
        prop_assert!(outcome.local_not_found);
        prop_assert_eq!(outcome.stopped, Some(StopReason::Deadline));
        prop_assert_eq!(&outcome.failed_at, &vec![first]);
        prop_assert!(outcome.pending.is_none());
        prop_assert_eq!(outcome.not_asked.len(), peer_count - 1);
        prop_assert_eq!(search.remaining_remotes(), peer_count - 1);
        prop_assert!(outcome.has_gaps());
    }

    #[test]
    fn search_all_not_found_exhausts_without_gaps(peer_count in 0usize..6usize) {
        let mut policies = BTreeMap::new();
        let mut entries = Vec::new();
        for i in 0..peer_count {
            let p = peer_id(i as u8);
            policies.insert(
                p.clone(),
                make_policy(&p, PeerClass::FullyTrusted, None, None),
            );
            entries.push(RemoteEntry {
                peer_id: p,
                priority: i as u32,
            });
        }
        let p = plan(
            RequestId([3u8; 32]),
            &entries,
            &policies,
            &BTreeSet::new(),
            None,
            0,
        );
        let mut search = Search::new(p, 10, true, 1_000);
        prop_assert_eq!(search.record_local(Answer::NotFound), Ok(()));

        for _ in 0..peer_count {
            match search.next(10) {
                Ok(Next::Ask(peer)) => {
                    prop_assert_eq!(search.record_remote(&peer, Answer::NotFound), Ok(()));
                }
                other => {
                    return Err(TestCaseError::fail(format!(
                        "expected Ask, got {other:?}"
                    )));
                }
            }
        }
        prop_assert_eq!(search.next(10), Ok(Next::Stop(StopReason::Exhausted)));

        let outcome = search.outcome();
        prop_assert_eq!(outcome.stopped, Some(StopReason::Exhausted));
        prop_assert_eq!(outcome.absent_at.len(), peer_count);
        prop_assert!(outcome.failed_at.is_empty());
        prop_assert!(outcome.not_asked.is_empty());
        prop_assert!(!outcome.has_gaps());
        prop_assert_eq!(SkipReason::DuplicateEntry.as_str(), "duplicate_entry");
    }
}

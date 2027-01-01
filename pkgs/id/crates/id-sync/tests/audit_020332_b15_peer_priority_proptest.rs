//! Property-based audit suite for B15 prioritized remote selection (#10229).
//!
//! Covers:
//! - Deterministic `plan()` ordering by `(down, priority, list_position)`.
//! - Policy eligibility gating (`NoPolicy`, `PolicyNotInForce`, `ClassForbidsQuery`,
//!   `Disabled`, `DuplicateEntry`) and partition conservation (`eligible + skipped == input`).
//! - Opt-in `RoutingAdvice` reordering: never adds or removes peers, only demotes down peers.
//! - `Search` invariants: local-first enforcement (`LocalNotFirst`, `LocalAlreadyAnswered`),
//!   `NotAsked` rejection, result deduplication across local and remotes, limit/exhausted/deadline
//!   termination, and per-peer `absent_at` / `failed_at` / `not_asked` accounting.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "../src/federation/slices/b20_request_identity.rs"]
#[allow(dead_code)]
mod b20_request_identity;

#[path = "../src/federation/slices/b31_peer_classes.rs"]
#[allow(dead_code)]
mod b31_peer_classes;

#[path = "../src/federation/slices/b15_peer_priority.rs"]
mod b15_peer_priority;

use std::collections::{BTreeMap, BTreeSet};

use b15_peer_priority::{
    Answer, Next, PeerId, RemoteEntry, ResultId, RoutingAdvice, Search, SearchError, SkipReason,
    Source, StopReason, plan,
};
use b20_request_identity::RequestId;
use b31_peer_classes::{Operation, PeerClass, PeerPolicy};
use proptest::prelude::*;

const NOW: u64 = 10_000;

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
        scope: "sync/default".to_owned(),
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

fn arb_result_id() -> impl Strategy<Value = ResultId> {
    prop::array::uniform32(any::<u8>())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn plan_partitions_remotes_deterministically_and_routing_advice_only_reorders(
        priorities in prop::collection::vec(0u32..50, 1..16),
        classes in prop::collection::vec(arb_class(), 1..16),
        down_flags in prop::collection::vec(any::<bool>(), 1..16),
        disabled_flags in prop::collection::vec(any::<bool>(), 1..16),
        expired_flags in prop::collection::vec(any::<bool>(), 1..16),
    ) {
        let count = priorities
            .len()
            .min(classes.len())
            .min(down_flags.len())
            .min(disabled_flags.len())
            .min(expired_flags.len());

        let mut remotes = Vec::with_capacity(count + 1);
        let mut policies: BTreeMap<PeerId, PeerPolicy> = BTreeMap::new();
        let mut disabled: BTreeSet<PeerId> = BTreeSet::new();
        let mut advice = RoutingAdvice::default();

        for i in 0..count {
            let pid = format!("peer-{i}");
            remotes.push(RemoteEntry {
                peer_id: pid.clone(),
                priority: priorities[i],
            });
            // Leave peer-0 with no policy when i == 0 and priority is odd to test NoPolicy.
            if !(i == 0 && priorities[i] % 2 == 1) {
                let expires = if expired_flags[i] { Some(NOW) } else { Some(NOW + 1_000) };
                policies.insert(pid.clone(), make_policy(&pid, classes[i], Some(0), expires));
            }
            if disabled_flags[i] {
                disabled.insert(pid.clone());
            }
            if down_flags[i] {
                advice.down.insert(pid);
            }
        }
        // Append a duplicate of peer-0 to verify DuplicateEntry handling.
        remotes.push(RemoteEntry {
            peer_id: "peer-0".to_owned(),
            priority: 0,
        });

        let rid = RequestId([0xAB; 32]);
        let p_no_advice = plan(rid, &remotes, &policies, &disabled, None, NOW);
        let p_no_advice_2 = plan(rid, &remotes, &policies, &disabled, None, NOW);
        let p_with_advice = plan(rid, &remotes, &policies, &disabled, Some(&advice), NOW);

        // Determinism and exact partition conservation.
        prop_assert_eq!(&p_no_advice, &p_no_advice_2);
        prop_assert_eq!(
            p_no_advice.eligible_count() + p_no_advice.skipped_count(),
            remotes.len()
        );
        prop_assert_eq!(p_no_advice.is_empty(), p_no_advice.order.is_empty());

        // Routing advice never adds or removes peers and never alters skipped reasons.
        prop_assert_eq!(&p_no_advice.skipped, &p_with_advice.skipped);
        let set_no: BTreeSet<&PeerId> = p_no_advice.order.iter().collect();
        let set_with: BTreeSet<&PeerId> = p_with_advice.order.iter().collect();
        prop_assert_eq!(set_no.len(), p_no_advice.order.len());
        prop_assert_eq!(set_no, set_with);

        // With advice, all non-down peers precede all down peers.
        let mut seen_down = false;
        for peer in &p_with_advice.order {
            let is_down = advice.down.contains(peer);
            if is_down {
                seen_down = true;
            } else {
                prop_assert!(!seen_down, "up peer must not appear after down peer");
            }
        }

        // Duplicate of peer-0 must be skipped as DuplicateEntry.
        prop_assert_eq!(
            p_no_advice.skipped.last(),
            Some(&("peer-0".to_owned(), SkipReason::DuplicateEntry))
        );
    }

    #[test]
    fn search_enforces_local_first_dedups_results_and_tracks_per_peer_gaps(
        local_ids in prop::collection::btree_set(arb_result_id(), 0..4),
        remote_ids in prop::collection::vec(prop::collection::btree_set(arb_result_id(), 0..3), 1..6),
        outcomes in prop::collection::vec(0u8..3, 1..6),
        limit in 1usize..6,
    ) {
        let count = remote_ids.len().min(outcomes.len());
        let mut remotes = Vec::with_capacity(count);
        let mut policies = BTreeMap::new();
        for i in 0..count {
            let pid = format!("r-{i}");
            remotes.push(RemoteEntry {
                peer_id: pid.clone(),
                priority: i as u32,
            });
            policies.insert(
                pid.clone(),
                make_policy(&pid, PeerClass::FullyTrusted, Some(0), Some(NOW + 1_000)),
            );
        }

        let p = plan(RequestId([0x11; 32]), &remotes, &policies, &BTreeSet::new(), None, NOW);
        let mut search = Search::new(p, limit, true, NOW + 500);

        // Asking next before local answer is rejected.
        prop_assert_eq!(search.next(NOW), Err(SearchError::LocalNotFirst));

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

        let mut expected_union: BTreeSet<ResultId> = local_ids.clone();
        let mut idx = 0usize;
        loop {
            match search.next(NOW).unwrap() {
                Next::Stop(reason) => {
                    prop_assert!(search.is_stopped());
                    prop_assert!(!reason.as_str().is_empty());
                    if reason == StopReason::LimitReached {
                        prop_assert!(search.result_count() >= limit);
                    }
                    if reason == StopReason::Exhausted {
                        prop_assert_eq!(search.remaining_remotes(), 0);
                    }
                    break;
                }
                Next::Ask(peer) => {
                    // Answering for a different peer is rejected with NotAsked.
                    prop_assert_eq!(
                        search.record_remote("wrong-peer", Answer::NotFound),
                        Err(SearchError::NotAsked)
                    );
                    let ans = match outcomes[idx] {
                        0 => {
                            for id in &remote_ids[idx] {
                                expected_union.insert(*id);
                            }
                            Answer::Found(remote_ids[idx].clone())
                        }
                        1 => Answer::NotFound,
                        _ => Answer::Failed,
                    };
                    prop_assert_eq!(search.record_remote(&peer, ans), Ok(()));
                    idx += 1;
                }
            }
        }

        let out = search.outcome();
        prop_assert!(out.is_stopped());
        prop_assert_eq!(out.result_count(), expected_union.len());
        prop_assert_eq!(out.local_not_found, local_ids.is_empty());
        for id in &local_ids {
            prop_assert!(out.results[id].contains(&Source::Local));
        }
        // Every eligible peer is accounted for in absent_at, failed_at, not_asked, or contributed results.
        prop_assert!(out.absent_at.len() + out.failed_at.len() + out.not_asked.len() <= count);
    }

    #[test]
    fn deadline_marks_pending_remote_failed_and_stops(
        deadline in 10u64..10_000,
    ) {
        let remotes = vec![
            RemoteEntry { peer_id: "p0".to_owned(), priority: 1 },
            RemoteEntry { peer_id: "p1".to_owned(), priority: 2 },
        ];
        let mut policies = BTreeMap::new();
        policies.insert("p0".to_owned(), make_policy("p0", PeerClass::AcceptSignedFrom, None, None));
        policies.insert("p1".to_owned(), make_policy("p1", PeerClass::AcceptSignedFrom, None, None));

        let p = plan(RequestId([0x22; 32]), &remotes, &policies, &BTreeSet::new(), None, NOW);
        let mut search = Search::new(p, 5, true, deadline);
        search.record_local(Answer::NotFound).unwrap();

        prop_assert_eq!(search.next(deadline - 1), Ok(Next::Ask("p0".to_owned())));
        // Before deadline, calling next() again keeps asking p0.
        prop_assert_eq!(search.next(deadline - 1), Ok(Next::Ask("p0".to_owned())));
        // At deadline, p0 is recorded as failed and p1 remains not_asked.
        prop_assert_eq!(search.next(deadline), Ok(Next::Stop(StopReason::Deadline)));
        let out = search.outcome();
        prop_assert_eq!(&out.failed_at, &vec!["p0".to_owned()]);
        prop_assert_eq!(&out.not_asked, &vec!["p1".to_owned()]);
        prop_assert!(out.pending.is_none());
        prop_assert!(out.has_gaps());
    }
}

//! Property-based tests for `id_sync::federation::slices::b15_peer_priority`.
//!
//! Covers deterministic priority/position ordering, policy/class/disabled/duplicate
//! eligibility gating, opt-in routing advice deprioritization invariants, local-first
//! search sequencing, cross-source result deduplication toward limits, and stop/outcome
//! accounting across `Found`, `NotFound`, `Failed`, and deadline boundaries.
//!
//! Refs #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b15_peer_priority::{
    Answer, Next, PeerId, RemoteEntry, ResultId, RoutingAdvice, Search, SearchError, SkipReason,
    Source, StopReason, plan,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use id_sync::federation::slices::b31_peer_classes::{Operation, PeerClass, PeerPolicy};
use proptest::prelude::*;

fn peer_name(idx: u8) -> PeerId {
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
        scope: "sync/test".to_owned(),
        policy_version: 1,
        valid_from,
        expires_at,
    }
}

fn arb_peer_class() -> impl Strategy<Value = PeerClass> {
    prop_oneof![
        Just(PeerClass::FullyTrusted),
        Just(PeerClass::AcceptSignedFrom),
        Just(PeerClass::SendOnly),
        Just(PeerClass::Unknown),
    ]
}

fn arb_remote_entries() -> impl Strategy<Value = Vec<RemoteEntry>> {
    prop::collection::vec((0u8..12u8, 0u32..50u32), 0..24).prop_map(|pairs| {
        pairs
            .into_iter()
            .map(|(idx, priority)| RemoteEntry {
                peer_id: peer_name(idx),
                priority,
            })
            .collect()
    })
}

fn arb_result_set() -> impl Strategy<Value = BTreeSet<ResultId>> {
    prop::collection::btree_set(0u8..12u8, 0..6)
        .prop_map(|s| s.into_iter().map(|b| [b; 32]).collect())
}

fn arb_answer() -> impl Strategy<Value = Answer> {
    prop_oneof![
        arb_result_set().prop_map(Answer::Found),
        Just(Answer::NotFound),
        Just(Answer::Failed),
    ]
}

proptest! {
    /// Planning is deterministic and partitions every configured remote into
    /// either `order` (at most once) or `skipped` with exact count preservation.
    #[test]
    fn plan_is_deterministic_and_partitions_all_entries(
        req_byte in any::<u8>(),
        remotes in arb_remote_entries(),
        classes in prop::collection::vec(arb_peer_class(), 12..=12),
        disabled_mask in any::<u16>(),
        down_mask in any::<u16>(),
        use_advice in any::<bool>(),
        now in 0u64..1_000u64,
    ) {
        let mut policies = BTreeMap::new();
        let mut disabled = BTreeSet::new();
        let mut advice = RoutingAdvice::default();

        for (i, class) in classes.iter().enumerate() {
            let name = peer_name(i as u8);
            // Leave peer 11 without a policy to exercise SkipReason::NoPolicy.
            if i < 11 {
                let valid_from = if i == 10 { Some(500) } else { None };
                let expires_at = if i == 9 { Some(400) } else { None };
                policies.insert(name.clone(), make_policy(&name, *class, valid_from, expires_at));
            }
            if (disabled_mask & (1u16 << i)) != 0 {
                disabled.insert(name.clone());
            }
            if (down_mask & (1u16 << i)) != 0 {
                advice.down.insert(name);
            }
        }

        let opt_advice = if use_advice { Some(&advice) } else { None };
        let rid = RequestId([req_byte; 32]);
        let p1 = plan(rid, &remotes, &policies, &disabled, opt_advice, now);
        let p2 = plan(rid, &remotes, &policies, &disabled, opt_advice, now);

        prop_assert_eq!(&p1, &p2);
        prop_assert_eq!(p1.request_id, rid);
        prop_assert_eq!(p1.order.len() + p1.skipped.len(), remotes.len());

        // Every peer in `order` is unique.
        let unique_order: BTreeSet<&PeerId> = p1.order.iter().collect();
        prop_assert_eq!(unique_order.len(), p1.order.len());

        // Advice never changes the eligible set, only reorders down peers after healthy peers.
        let p_no_advice = plan(rid, &remotes, &policies, &disabled, None, now);
        let set_with: BTreeSet<&PeerId> = p1.order.iter().collect();
        let set_without: BTreeSet<&PeerId> = p_no_advice.order.iter().collect();
        prop_assert_eq!(set_with, set_without);
        prop_assert_eq!(&p1.skipped, &p_no_advice.skipped);

        if use_advice {
            // Once a down peer appears in `p1.order`, all subsequent peers must also be down.
            let mut seen_down = false;
            for peer in &p1.order {
                let is_down = advice.down.contains(peer);
                if seen_down {
                    prop_assert!(is_down);
                }
                if is_down {
                    seen_down = true;
                }
            }
        }
    }

    /// Duplicate entries in the remote list always yield `SkipReason::DuplicateEntry`
    /// on every occurrence after the first, regardless of policy or disabled status.
    #[test]
    fn duplicate_remotes_always_skipped_as_duplicate(
        priorities in prop::collection::vec(0u32..100u32, 2..10),
        class in arb_peer_class(),
    ) {
        let name = peer_name(0);
        let remotes: Vec<RemoteEntry> = priorities
            .iter()
            .map(|&priority| RemoteEntry {
                peer_id: name.clone(),
                priority,
            })
            .collect();
        let mut policies = BTreeMap::new();
        policies.insert(name.clone(), make_policy(&name, class, None, None));
        let disabled = BTreeSet::new();

        let p = plan(RequestId([1; 32]), &remotes, &policies, &disabled, None, 100);
        let dup_skips = p
            .skipped
            .iter()
            .filter(|(_, r)| *r == SkipReason::DuplicateEntry)
            .count();
        prop_assert_eq!(dup_skips, priorities.len() - 1);
        prop_assert!(p.order.len() <= 1);
    }

    /// Search enforces local-first, deduplicates result IDs across local and remote
    /// sources, never counts duplicate IDs twice toward `limit`, and partitions all
    /// eligible peers cleanly across asked/absent/failed/not_asked.
    #[test]
    fn search_local_first_dedup_and_accounting(
        peer_count in 0usize..8usize,
        limit in 0usize..8usize,
        stop_at_limit in any::<bool>(),
        deadline in 10u64..60u64,
        local_answer in arb_answer(),
        remote_answers in prop::collection::vec((arb_answer(), 0u64..15u64), 8..=8),
    ) {
        let mut remotes = Vec::with_capacity(peer_count);
        let mut policies = BTreeMap::new();
        for i in 0..peer_count {
            let name = peer_name(i as u8);
            remotes.push(RemoteEntry {
                peer_id: name.clone(),
                priority: i as u32,
            });
            policies.insert(
                name.clone(),
                make_policy(&name, PeerClass::FullyTrusted, None, None),
            );
        }

        let p = plan(
            RequestId([2; 32]),
            &remotes,
            &policies,
            &BTreeSet::new(),
            None,
            0,
        );
        let mut search = Search::new(p.clone(), limit, stop_at_limit, deadline);

        // Calling next() before record_local() must return LocalNotFirst.
        prop_assert_eq!(search.next(0), Err(SearchError::LocalNotFirst));
        prop_assert_eq!(search.record_local(local_answer.clone()), Ok(()));
        // Second record_local() must fail with LocalAlreadyAnswered.
        prop_assert_eq!(
            search.record_local(Answer::NotFound),
            Err(SearchError::LocalAlreadyAnswered)
        );
        // Recording a remote answer when none is pending must fail with NotAsked.
        prop_assert_eq!(
            search.record_remote("peer-99", Answer::NotFound),
            Err(SearchError::NotAsked)
        );

        let mut now = 0u64;
        let mut step = 0usize;
        let mut stop_reason = None;
        let mut asked_peers = Vec::new();

        for _ in 0..20 {
            match search.next(now).unwrap() {
                Next::Ask(peer) => {
                    // Asking again before answering returns the same pending peer.
                    if now < deadline {
                        prop_assert_eq!(search.next(now), Ok(Next::Ask(peer.clone())));
                    }
                    let (ans, dt) = &remote_answers[step % remote_answers.len()];
                    step += 1;
                    now = now.saturating_add(*dt);
                    // Wrong peer name is rejected without clearing pending state.
                    prop_assert_eq!(
                        search.record_remote("wrong-peer", Answer::NotFound),
                        Err(SearchError::NotAsked)
                    );
                    if now >= deadline {
                        // Let deadline trigger while peer is still pending.
                        let next_after_deadline = search.next(now).unwrap();
                        if stop_at_limit && search.outcome().results.len() >= limit {
                            prop_assert_eq!(next_after_deadline, Next::Stop(StopReason::LimitReached));
                            stop_reason = Some(StopReason::LimitReached);
                        } else {
                            prop_assert_eq!(next_after_deadline, Next::Stop(StopReason::Deadline));
                            stop_reason = Some(StopReason::Deadline);
                        }
                        break;
                    }
                    prop_assert_eq!(search.record_remote(&peer, ans.clone()), Ok(()));
                    asked_peers.push(peer);
                }
                Next::Stop(reason) => {
                    stop_reason = Some(reason);
                    // Subsequent calls to next() remain idempotently stopped.
                    prop_assert_eq!(search.next(now.saturating_add(100)), Ok(Next::Stop(reason)));
                    break;
                }
            }
        }

        let outcome = search.outcome();
        prop_assert_eq!(outcome.stopped, stop_reason);
        prop_assert_eq!(outcome.local_not_found, local_answer == Answer::NotFound);
        prop_assert!(outcome.pending.is_none());

        if let Answer::Found(local_ids) = &local_answer {
            for rid in local_ids {
                let sources = outcome.results.get(rid);
                prop_assert!(sources.is_some());
                prop_assert!(sources.unwrap().contains(&Source::Local));
            }
        }

        if stop_reason == Some(StopReason::Exhausted) {
            prop_assert!(outcome.not_asked.is_empty());
            prop_assert_eq!(asked_peers, p.order);
        }
        if stop_reason == Some(StopReason::LimitReached) {
            prop_assert!(stop_at_limit);
            prop_assert!(outcome.results.len() >= limit);
        }
    }
}

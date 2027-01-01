//! Property-based audit tests for `id_sync::federation::slices::b15_peer_priority` (slice B15).
//!
//! Produced by Run 202 (`Gemini 22:47:44 id-sync audit`, seed `8d6d3458dd1d2131`).
//! Refs #10229, Refs #4406, Refs #25105.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b15_peer_priority::{
    Answer, Next, PeerId, RemoteEntry, ResultId, RoutingAdvice, Search, SearchError, SkipReason,
    Source, StopReason, plan,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use id_sync::federation::slices::b31_peer_classes::{PeerClass, PeerPolicy};
use proptest::prelude::*;

fn peer_id_strategy() -> impl Strategy<Value = PeerId> {
    (0u8..8u8).prop_map(|i| format!("peer-{i}"))
}

fn peer_class_strategy() -> impl Strategy<Value = PeerClass> {
    prop_oneof![
        Just(PeerClass::FullyTrusted),
        Just(PeerClass::SendOnly),
        Just(PeerClass::AcceptSignedFrom),
        Just(PeerClass::Unknown),
    ]
}

fn remote_entry_strategy() -> impl Strategy<Value = RemoteEntry> {
    (peer_id_strategy(), 0u32..16u32)
        .prop_map(|(peer_id, priority)| RemoteEntry { peer_id, priority })
}

fn policy_strategy(peer_id: PeerId) -> impl Strategy<Value = PeerPolicy> {
    (
        peer_class_strategy(),
        prop::option::of(0u64..200u64),
        prop::option::of(0u64..200u64),
    )
        .prop_map(move |(class, valid_from, expires_at)| PeerPolicy {
            peer_id: peer_id.clone(),
            class,
            operations: BTreeSet::new(),
            relay_granted: false,
            scope: "default".to_owned(),
            policy_version: 1,
            valid_from,
            expires_at,
        })
}

fn policies_strategy() -> impl Strategy<Value = BTreeMap<PeerId, PeerPolicy>> {
    prop::collection::vec(
        peer_id_strategy()
            .prop_flat_map(|pid| policy_strategy(pid.clone()).prop_map(move |p| (pid.clone(), p))),
        0..8,
    )
    .prop_map(|pairs| pairs.into_iter().collect())
}

fn result_id_strategy() -> impl Strategy<Value = ResultId> {
    (0u8..12u8).prop_map(|b| [b; 32])
}

fn answer_strategy() -> impl Strategy<Value = Answer> {
    prop_oneof![
        prop::collection::btree_set(result_id_strategy(), 0..4).prop_map(Answer::Found),
        Just(Answer::NotFound),
        Just(Answer::Failed),
    ]
}

proptest! {
    #[test]
    fn prop_plan_partitions_remotes_and_deduplicates_peers(
        req_byte in any::<u8>(),
        remotes in prop::collection::vec(remote_entry_strategy(), 0..16),
        policies in policies_strategy(),
        disabled in prop::collection::btree_set(peer_id_strategy(), 0..6),
        down in prop::collection::btree_set(peer_id_strategy(), 0..6),
        use_advice in any::<bool>(),
        now in 0u64..200u64,
    ) {
        let req_id = RequestId([req_byte; 32]);
        let advice = RoutingAdvice { down };
        let advice_opt = if use_advice { Some(&advice) } else { None };
        let p = plan(req_id, &remotes, &policies, &disabled, advice_opt, now);

        prop_assert_eq!(p.request_id, req_id);
        prop_assert_eq!(p.eligible_count(), p.order.len());
        prop_assert_eq!(p.skipped_count(), p.skipped.len());
        prop_assert_eq!(p.is_empty(), p.order.is_empty());
        prop_assert_eq!(p.eligible_count() + p.skipped_count(), remotes.len());

        let unique_eligible: BTreeSet<&PeerId> = p.order.iter().collect();
        prop_assert_eq!(unique_eligible.len(), p.order.len());

        for peer in &p.order {
            let pol = policies.get(peer);
            prop_assert!(pol.is_some());
            if let Some(pol) = pol {
                prop_assert!(pol.in_force_at(now));
                prop_assert!(matches!(
                    pol.class,
                    PeerClass::FullyTrusted | PeerClass::AcceptSignedFrom
                ));
            }
            prop_assert!(!disabled.contains(peer));
        }

        let mut seen = BTreeSet::new();
        let mut expected_dup_count = 0usize;
        for entry in &remotes {
            if !seen.insert(entry.peer_id.as_str()) {
                expected_dup_count += 1;
            }
        }
        let actual_dup_count = p
            .skipped
            .iter()
            .filter(|(_, reason)| *reason == SkipReason::DuplicateEntry)
            .count();
        prop_assert_eq!(actual_dup_count, expected_dup_count);
    }

    #[test]
    fn prop_plan_ordering_deterministic_and_advice_only_reorders(
        remotes in prop::collection::vec(remote_entry_strategy(), 0..16),
        policies in policies_strategy(),
        disabled in prop::collection::btree_set(peer_id_strategy(), 0..6),
        down in prop::collection::btree_set(peer_id_strategy(), 0..6),
        now in 0u64..200u64,
    ) {
        let req_id = RequestId([7u8; 32]);
        let advice = RoutingAdvice { down: down.clone() };

        let p_base_1 = plan(req_id, &remotes, &policies, &disabled, None, now);
        let p_base_2 = plan(req_id, &remotes, &policies, &disabled, None, now);
        prop_assert_eq!(&p_base_1, &p_base_2);

        let p_adv = plan(req_id, &remotes, &policies, &disabled, Some(&advice), now);

        // Advice never removes or adds eligible peers and never alters skipped reasons.
        let base_set: BTreeSet<&PeerId> = p_base_1.order.iter().collect();
        let adv_set: BTreeSet<&PeerId> = p_adv.order.iter().collect();
        prop_assert_eq!(base_set, adv_set);
        prop_assert_eq!(&p_base_1.skipped, &p_adv.skipped);

        // First occurrence map for (priority, position) verification.
        let mut first_key: BTreeMap<PeerId, (u32, usize)> = BTreeMap::new();
        for (pos, entry) in remotes.iter().enumerate() {
            first_key.entry(entry.peer_id.clone()).or_insert((entry.priority, pos));
        }

        for pair in p_base_1.order.windows(2) {
            prop_assert!(first_key[&pair[0]] < first_key[&pair[1]]);
        }
        for pair in p_adv.order.windows(2) {
            let k0 = (down.contains(&pair[0]), first_key[&pair[0]]);
            let k1 = (down.contains(&pair[1]), first_key[&pair[1]]);
            prop_assert!(k0 < k1);
        }
    }

    #[test]
    fn prop_plan_skip_reason_precedence_and_labels(
        has_policy in any::<bool>(),
        class in peer_class_strategy(),
        valid_from in prop::option::of(0u64..100u64),
        expires_at in prop::option::of(0u64..100u64),
        is_disabled in any::<bool>(),
        now in 0u64..100u64,
    ) {
        let peer = "peer-0".to_owned();
        let remotes = vec![RemoteEntry {
            peer_id: peer.clone(),
            priority: 1,
        }];
        let mut policies = BTreeMap::new();
        if has_policy {
            policies.insert(
                peer.clone(),
                PeerPolicy {
                    peer_id: peer.clone(),
                    class,
                    operations: BTreeSet::new(),
                    relay_granted: false,
                    scope: "s".to_owned(),
                    policy_version: 1,
                    valid_from,
                    expires_at,
                },
            );
        }
        let mut disabled = BTreeSet::new();
        if is_disabled {
            disabled.insert(peer.clone());
        }

        let p = plan(RequestId([1u8; 32]), &remotes, &policies, &disabled, None, now);
        let expected_reason = if !has_policy {
            Some(SkipReason::NoPolicy)
        } else if !policies[&peer].in_force_at(now) {
            Some(SkipReason::PolicyNotInForce)
        } else if !matches!(class, PeerClass::FullyTrusted | PeerClass::AcceptSignedFrom) {
            Some(SkipReason::ClassForbidsQuery)
        } else if is_disabled {
            Some(SkipReason::Disabled)
        } else {
            None
        };

        match expected_reason {
            Some(r) => {
                prop_assert!(p.is_empty());
                prop_assert_eq!(p.skipped, vec![(peer, r)]);
            }
            None => {
                prop_assert_eq!(p.order, vec![peer]);
                prop_assert!(p.skipped.is_empty());
            }
        }

        let skip_labels: BTreeSet<&str> = [
            SkipReason::NoPolicy,
            SkipReason::PolicyNotInForce,
            SkipReason::ClassForbidsQuery,
            SkipReason::Disabled,
            SkipReason::DuplicateEntry,
        ]
        .iter()
        .map(|r| r.as_str())
        .collect();
        prop_assert_eq!(skip_labels.len(), 5);

        let stop_labels: BTreeSet<&str> = [
            StopReason::LimitReached,
            StopReason::Exhausted,
            StopReason::Deadline,
        ]
        .iter()
        .map(|r| r.as_str())
        .collect();
        prop_assert_eq!(stop_labels.len(), 3);
    }

    #[test]
    fn prop_search_requires_local_first_and_rejects_protocol_violations(
        local_ans in answer_strategy(),
        deadline in 10u64..100u64,
        now in 0u64..10u64,
    ) {
        let mut policies = BTreeMap::new();
        for i in 0..2u8 {
            let pid = format!("peer-{i}");
            policies.insert(
                pid.clone(),
                PeerPolicy {
                    peer_id: pid,
                    class: PeerClass::FullyTrusted,
                    operations: BTreeSet::new(),
                    relay_granted: false,
                    scope: "s".to_owned(),
                    policy_version: 1,
                    valid_from: None,
                    expires_at: None,
                },
            );
        }
        let remotes = vec![
            RemoteEntry { peer_id: "peer-0".to_owned(), priority: 1 },
            RemoteEntry { peer_id: "peer-1".to_owned(), priority: 2 },
        ];
        let p = plan(RequestId([2u8; 32]), &remotes, &policies, &BTreeSet::new(), None, now);
        let mut search = Search::new(p, 5, false, deadline);

        prop_assert_eq!(search.next(now), Err(SearchError::LocalNotFirst));
        prop_assert_eq!(search.record_remote("peer-0", Answer::NotFound), Err(SearchError::NotAsked));

        prop_assert_eq!(search.record_local(local_ans.clone()), Ok(()));
        prop_assert_eq!(search.record_local(local_ans), Err(SearchError::LocalAlreadyAnswered));

        let step = search.next(now);
        prop_assert_eq!(step, Ok(Next::Ask("peer-0".to_owned())));
        // Calling next() again while peer-0 is pending asks peer-0 again.
        prop_assert_eq!(search.next(now), Ok(Next::Ask("peer-0".to_owned())));
        // Recording an answer for peer-1 while peer-0 is pending fails.
        prop_assert_eq!(search.record_remote("peer-1", Answer::NotFound), Err(SearchError::NotAsked));
    }

    #[test]
    fn prop_search_dedup_limit_deadline_and_gap_invariants(
        peer_count in 0usize..6usize,
        local_ans in answer_strategy(),
        remote_answers in prop::collection::vec(answer_strategy(), 6),
        limit in 0usize..8usize,
        stop_at_limit in any::<bool>(),
        deadline_step in 0usize..8usize,
    ) {
        let mut policies = BTreeMap::new();
        let mut remotes = Vec::new();
        for i in 0..peer_count {
            let pid = format!("peer-{i}");
            policies.insert(
                pid.clone(),
                PeerPolicy {
                    peer_id: pid.clone(),
                    class: PeerClass::AcceptSignedFrom,
                    operations: BTreeSet::new(),
                    relay_granted: false,
                    scope: "s".to_owned(),
                    policy_version: 1,
                    valid_from: None,
                    expires_at: None,
                },
            );
            remotes.push(RemoteEntry {
                peer_id: pid,
                priority: u32::try_from(i).unwrap_or(u32::MAX),
            });
        }

        let deadline = u64::try_from(deadline_step).unwrap_or(0) * 10;
        let p = plan(RequestId([3u8; 32]), &remotes, &policies, &BTreeSet::new(), None, 0);
        let total_eligible = p.order.len();
        let mut search = Search::new(p, limit, stop_at_limit, deadline);
        prop_assert_eq!(search.record_local(local_ans.clone()), Ok(()));

        let mut expected_sources: BTreeMap<ResultId, BTreeSet<Source>> = BTreeMap::new();
        if let Answer::Found(ids) = &local_ans {
            for id in ids {
                expected_sources.entry(*id).or_default().insert(Source::Local);
            }
        }

        let mut asked_peers = BTreeSet::new();
        let mut found_peers = BTreeSet::new();
        let mut tick = 0u64;
        let mut stop_reason = None;

        for idx in 0..=(peer_count + 1) {
            match search.next(tick).unwrap() {
                Next::Ask(peer) => {
                    prop_assert!(asked_peers.insert(peer.clone()));
                    let ans = remote_answers[idx % remote_answers.len()].clone();
                    if let Answer::Found(ids) = &ans {
                        found_peers.insert(peer.clone());
                        for id in ids {
                            expected_sources
                                .entry(*id)
                                .or_default()
                                .insert(Source::Remote(peer.clone()));
                        }
                    }
                    prop_assert_eq!(search.record_remote(&peer, ans), Ok(()));
                    tick = tick.saturating_add(10);
                }
                Next::Stop(reason) => {
                    stop_reason = Some(reason);
                    // Subsequent next() calls are idempotent once stopped.
                    prop_assert_eq!(search.next(tick.saturating_add(100)), Ok(Next::Stop(reason)));
                    break;
                }
            }
        }

        let out = search.outcome();
        prop_assert!(stop_reason.is_some());
        prop_assert_eq!(out.stopped, stop_reason);
        prop_assert_eq!(search.is_stopped(), out.is_stopped());
        prop_assert_eq!(search.result_count(), out.result_count());
        prop_assert_eq!(out.result_count(), out.results.len());
        prop_assert_eq!(&out.results, &expected_sources);
        prop_assert_eq!(out.local_not_found, local_ans == Answer::NotFound);
        prop_assert_eq!(search.remaining_remotes(), out.not_asked.len());
        prop_assert!(out.pending.is_none());
        prop_assert_eq!(
            out.has_gaps(),
            !out.failed_at.is_empty() || !out.not_asked.is_empty() || out.pending.is_some()
        );

        let accounted = found_peers.len() + out.absent_at.len() + out.failed_at.len() + out.not_asked.len();
        prop_assert_eq!(accounted, total_eligible);
    }
}

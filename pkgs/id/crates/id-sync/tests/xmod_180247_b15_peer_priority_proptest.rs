//! Property-based invariants for `id_sync::federation::slices::b15_peer_priority`
//! (Refs #10229, #9144, #4406).
//!
//! Strictly additive integration test suite with zero unwrap, expect, or panic
//! calls. Covers deterministic priority and tie-break planning, B31 policy/class
//! and duplicate skip-reason precedence, `RoutingAdvice` demotion without removal
//! or eligibility escalation, `Search` local-first enforcement, cross-source
//! result deduplication, `LimitReached`/`Deadline`/`Exhausted` stop semantics,
//! pending-remote failure on deadline, and `Outcome` gap/partition accounting.

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b15_peer_priority::{
    Answer, Next, Plan, RemoteEntry, ResultId, RoutingAdvice, Search, SearchError, SkipReason,
    Source, StopReason, plan,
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
        scope: String::from("global"),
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

fn arb_peer_name() -> impl Strategy<Value = String> {
    (0u8..12).prop_map(|n| format!("peer-{n}"))
}

fn arb_remote_entry() -> impl Strategy<Value = RemoteEntry> {
    (arb_peer_name(), 0u32..50).prop_map(|(peer_id, priority)| RemoteEntry { peer_id, priority })
}

fn arb_result_id() -> impl Strategy<Value = ResultId> {
    (0u8..16).prop_map(|b| [b; 32])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_plan_determinism_partition_and_priority_tie_break(
        req_bytes in any::<[u8; 32]>(),
        remotes in prop::collection::vec(arb_remote_entry(), 0..=24),
        policy_specs in prop::collection::vec(
            (arb_peer_name(), arb_peer_class(), any::<bool>()),
            0..=12,
        ),
        disabled_peers in prop::collection::btree_set(arb_peer_name(), 0..=6),
        now in 10u64..100,
    ) {
        let mut policies = BTreeMap::new();
        for (peer_id, class, in_force) in policy_specs {
            let (valid_from, expires_at) = if in_force {
                (Some(0), Some(200))
            } else {
                (Some(0), Some(5))
            };
            policies.insert(
                peer_id.clone(),
                make_policy(&peer_id, class, valid_from, expires_at),
            );
        }

        let req_id = RequestId(req_bytes);
        let p1 = plan(req_id, &remotes, &policies, &disabled_peers, None, now);
        let p2 = plan(req_id, &remotes, &policies, &disabled_peers, None, now);

        // Strict determinism on identical inputs.
        prop_assert_eq!(&p1, &p2);
        prop_assert_eq!(p1.request_id, req_id);
        prop_assert_eq!(p1.eligible_count() + p1.skipped_count(), remotes.len());
        prop_assert_eq!(p1.is_empty(), p1.order.is_empty());

        // All ordered peers are unique, eligible, and not disabled.
        let mut unique = BTreeSet::new();
        let mut first_pos: BTreeMap<&str, (u32, usize)> = BTreeMap::new();
        for (pos, entry) in remotes.iter().enumerate() {
            first_pos
                .entry(entry.peer_id.as_str())
                .or_insert((entry.priority, pos));
        }

        let mut prev_key: Option<(u32, usize)> = None;
        for peer in &p1.order {
            prop_assert!(unique.insert(peer.as_str()));
            prop_assert!(!disabled_peers.contains(peer));
            let pol = policies.get(peer);
            prop_assert!(pol.is_some());
            if let Some(pol) = pol {
                prop_assert!(pol.in_force_at(now));
                prop_assert!(matches!(
                    pol.class,
                    PeerClass::FullyTrusted | PeerClass::AcceptSignedFrom
                ));
            }
            if let Some(key) = first_pos.get(peer.as_str()).copied() {
                if let Some(prev) = prev_key {
                    prop_assert!(prev <= key);
                }
                prev_key = Some(key);
            }
        }
    }

    #[test]
    fn prop_plan_skip_reason_precedence_and_duplicate_first_wins(
        req_bytes in any::<[u8; 32]>(),
        prio_a in 0u32..100,
        prio_b in 0u32..100,
        now in 50u64..150,
    ) {
        let mut policies = BTreeMap::new();
        policies.insert(
            String::from("expired"),
            make_policy("expired", PeerClass::FullyTrusted, Some(0), Some(10)),
        );
        policies.insert(
            String::from("send-only"),
            make_policy("send-only", PeerClass::SendOnly, Some(0), Some(200)),
        );
        policies.insert(
            String::from("unknown"),
            make_policy("unknown", PeerClass::Unknown, Some(0), Some(200)),
        );
        policies.insert(
            String::from("disabled"),
            make_policy("disabled", PeerClass::AcceptSignedFrom, Some(0), Some(200)),
        );
        policies.insert(
            String::from("ok"),
            make_policy("ok", PeerClass::FullyTrusted, Some(0), Some(200)),
        );

        let mut disabled = BTreeSet::new();
        disabled.insert(String::from("disabled"));
        disabled.insert(String::from("send-only"));
        disabled.insert(String::from("expired"));

        let remotes = vec![
            RemoteEntry { peer_id: String::from("no-pol"), priority: prio_a },
            RemoteEntry { peer_id: String::from("expired"), priority: prio_a },
            RemoteEntry { peer_id: String::from("send-only"), priority: prio_a },
            RemoteEntry { peer_id: String::from("unknown"), priority: prio_a },
            RemoteEntry { peer_id: String::from("disabled"), priority: prio_a },
            RemoteEntry { peer_id: String::from("ok"), priority: prio_a },
            RemoteEntry { peer_id: String::from("ok"), priority: prio_b },
            RemoteEntry { peer_id: String::from("no-pol"), priority: prio_b },
        ];

        let p = plan(RequestId(req_bytes), &remotes, &policies, &disabled, None, now);
        prop_assert_eq!(p.order, vec![String::from("ok")]);
        prop_assert_eq!(
            p.skipped,
            vec![
                (String::from("no-pol"), SkipReason::NoPolicy),
                (String::from("expired"), SkipReason::PolicyNotInForce),
                (String::from("send-only"), SkipReason::ClassForbidsQuery),
                (String::from("unknown"), SkipReason::ClassForbidsQuery),
                (String::from("disabled"), SkipReason::Disabled),
                (String::from("ok"), SkipReason::DuplicateEntry),
                (String::from("no-pol"), SkipReason::DuplicateEntry),
            ]
        );
    }

    #[test]
    fn prop_routing_advice_demotes_down_peers_without_removal_or_escalation(
        req_bytes in any::<[u8; 32]>(),
        remotes in prop::collection::vec(arb_remote_entry(), 0..=20),
        down_peers in prop::collection::btree_set(arb_peer_name(), 0..=8),
        disabled_peers in prop::collection::btree_set(arb_peer_name(), 0..=4),
    ) {
        let mut policies = BTreeMap::new();
        for n in 0u8..12 {
            let name = format!("peer-{n}");
            let class = if n % 3 == 0 {
                PeerClass::SendOnly
            } else {
                PeerClass::FullyTrusted
            };
            policies.insert(name.clone(), make_policy(&name, class, Some(0), Some(100)));
        }

        let advice = RoutingAdvice { down: down_peers };
        let baseline = plan(RequestId(req_bytes), &remotes, &policies, &disabled_peers, None, 50);
        let advised = plan(
            RequestId(req_bytes),
            &remotes,
            &policies,
            &disabled_peers,
            Some(&advice),
            50,
        );

        // Advice never alters eligibility or skipped reasons.
        prop_assert_eq!(&baseline.skipped, &advised.skipped);
        let base_set: BTreeSet<&str> = baseline.order.iter().map(String::as_str).collect();
        let adv_set: BTreeSet<&str> = advised.order.iter().map(String::as_str).collect();
        prop_assert_eq!(base_set, adv_set);

        // Non-down peers all precede down peers, preserving relative order in each half.
        let expected_up: Vec<String> = baseline
            .order
            .iter()
            .filter(|p| !advice.down.contains(*p))
            .cloned()
            .collect();
        let expected_down: Vec<String> = baseline
            .order
            .iter()
            .filter(|p| advice.down.contains(*p))
            .cloned()
            .collect();
        let mut expected = expected_up;
        expected.extend(expected_down);
        prop_assert_eq!(advised.order, expected);
    }

    #[test]
    fn prop_search_local_first_and_single_answer_enforcement(
        req_bytes in any::<[u8; 32]>(),
        now in 0u64..100,
        deadline in 100u64..200,
    ) {
        let p = Plan {
            request_id: RequestId(req_bytes),
            order: vec![String::from("peer-a"), String::from("peer-b")],
            skipped: Vec::new(),
        };
        let mut search = Search::new(p, 5, true, deadline);

        // Remotes cannot be consulted before local answers.
        prop_assert_eq!(search.next(now), Err(SearchError::LocalNotFirst));
        prop_assert_eq!(
            search.record_remote("peer-a", Answer::NotFound),
            Err(SearchError::NotAsked)
        );

        // Local answers exactly once.
        prop_assert_eq!(search.record_local(Answer::NotFound), Ok(()));
        prop_assert_eq!(
            search.record_local(Answer::NotFound),
            Err(SearchError::LocalAlreadyAnswered)
        );

        // Wrong peer answer is rejected without clearing pending peer.
        prop_assert_eq!(search.next(now), Ok(Next::Ask(String::from("peer-a"))));
        prop_assert_eq!(
            search.record_remote("peer-b", Answer::NotFound),
            Err(SearchError::NotAsked)
        );
        prop_assert_eq!(search.outcome().pending, Some(String::from("peer-a")));
    }

    #[test]
    fn prop_search_deduplicates_results_and_respects_stop_at_limit(
        req_bytes in any::<[u8; 32]>(),
        local_ids in prop::collection::btree_set(arb_result_id(), 0..=4),
        remote_a_ids in prop::collection::btree_set(arb_result_id(), 0..=4),
        remote_b_ids in prop::collection::btree_set(arb_result_id(), 0..=4),
        limit in 1usize..=6,
    ) {
        let mk_plan = || Plan {
            request_id: RequestId(req_bytes),
            order: vec![String::from("peer-a"), String::from("peer-b")],
            skipped: Vec::new(),
        };

        // Case 1: stop_at_limit = true
        let mut s_stop = Search::new(mk_plan(), limit, true, 100);
        prop_assert_eq!(s_stop.record_local(Answer::Found(local_ids.clone())), Ok(()));
        if local_ids.len() >= limit {
            prop_assert_eq!(s_stop.next(10), Ok(Next::Stop(StopReason::LimitReached)));
            prop_assert_eq!(s_stop.outcome().not_asked.len(), 2);
        } else {
            prop_assert_eq!(s_stop.next(10), Ok(Next::Ask(String::from("peer-a"))));
            prop_assert_eq!(
                s_stop.record_remote("peer-a", Answer::Found(remote_a_ids.clone())),
                Ok(())
            );
            let mut union_a = local_ids.clone();
            union_a.extend(remote_a_ids.iter().copied());
            prop_assert_eq!(s_stop.result_count(), union_a.len());
            if union_a.len() >= limit {
                prop_assert_eq!(s_stop.next(20), Ok(Next::Stop(StopReason::LimitReached)));
                prop_assert_eq!(s_stop.outcome().not_asked, vec![String::from("peer-b")]);
            } else {
                prop_assert_eq!(s_stop.next(20), Ok(Next::Ask(String::from("peer-b"))));
                prop_assert_eq!(
                    s_stop.record_remote("peer-b", Answer::Found(remote_b_ids.clone())),
                    Ok(())
                );
            }
        }

        // Case 2: stop_at_limit = false exhausts all remotes and records every source.
        let mut s_all = Search::new(mk_plan(), limit, false, 100);
        prop_assert_eq!(s_all.record_local(Answer::Found(local_ids.clone())), Ok(()));
        prop_assert_eq!(s_all.next(10), Ok(Next::Ask(String::from("peer-a"))));
        prop_assert_eq!(
            s_all.record_remote("peer-a", Answer::Found(remote_a_ids.clone())),
            Ok(())
        );
        prop_assert_eq!(s_all.next(20), Ok(Next::Ask(String::from("peer-b"))));
        prop_assert_eq!(
            s_all.record_remote("peer-b", Answer::Found(remote_b_ids.clone())),
            Ok(())
        );
        prop_assert_eq!(s_all.next(30), Ok(Next::Stop(StopReason::Exhausted)));

        let outcome = s_all.outcome();
        for id in &local_ids {
            prop_assert!(outcome.results.get(id).is_some_and(|s| s.contains(&Source::Local)));
        }
        for id in &remote_a_ids {
            prop_assert!(
                outcome
                    .results
                    .get(id)
                    .is_some_and(|s| s.contains(&Source::Remote(String::from("peer-a"))))
            );
        }
        for id in &remote_b_ids {
            prop_assert!(
                outcome
                    .results
                    .get(id)
                    .is_some_and(|s| s.contains(&Source::Remote(String::from("peer-b"))))
            );
        }
    }

    #[test]
    fn prop_search_deadline_fails_pending_remote_and_is_sticky(
        req_bytes in any::<[u8; 32]>(),
        deadline in 10u64..10_000,
        before_offset in 1u64..10,
        after_offset in 0u64..100,
    ) {
        let t_before = deadline.saturating_sub(before_offset);
        let t_after = deadline.saturating_add(after_offset);
        let p = Plan {
            request_id: RequestId(req_bytes),
            order: vec![String::from("peer-1"), String::from("peer-2")],
            skipped: Vec::new(),
        };
        let mut search = Search::new(p, 10, true, deadline);
        prop_assert_eq!(search.record_local(Answer::NotFound), Ok(()));

        // Repeated next() before deadline re-asks the same pending remote.
        prop_assert_eq!(search.next(t_before), Ok(Next::Ask(String::from("peer-1"))));
        prop_assert_eq!(search.next(t_before), Ok(Next::Ask(String::from("peer-1"))));
        prop_assert_eq!(search.remaining_remotes(), 1);

        // Passing deadline fails the pending remote and stops the search.
        prop_assert_eq!(search.next(t_after), Ok(Next::Stop(StopReason::Deadline)));
        prop_assert!(search.is_stopped());

        let outcome = search.outcome();
        prop_assert_eq!(outcome.stopped, Some(StopReason::Deadline));
        prop_assert_eq!(outcome.pending.as_ref(), None);
        prop_assert_eq!(&outcome.failed_at, &vec![String::from("peer-1")]);
        prop_assert_eq!(&outcome.not_asked, &vec![String::from("peer-2")]);
        prop_assert!(outcome.has_gaps());

        // Stop reason is sticky even if a later call passes an earlier timestamp.
        prop_assert_eq!(search.next(t_before), Ok(Next::Stop(StopReason::Deadline)));
    }

    #[test]
    fn prop_search_exhausted_partitions_all_eligible_remotes(
        req_bytes in any::<[u8; 32]>(),
        outcomes_spec in prop::collection::vec(0u8..3, 0..=12),
    ) {
        let order: Vec<String> = (0..outcomes_spec.len())
            .map(|i| format!("peer-{i}"))
            .collect();
        let eligible_len = order.len();
        let p = Plan {
            request_id: RequestId(req_bytes),
            order,
            skipped: Vec::new(),
        };
        let mut search = Search::new(p, 100, false, 1000);
        prop_assert_eq!(search.record_local(Answer::NotFound), Ok(()));

        let mut expected_found_peers = BTreeSet::new();
        for (idx, kind) in outcomes_spec.iter().enumerate() {
            let expected_peer = format!("peer-{idx}");
            prop_assert_eq!(search.next(10), Ok(Next::Ask(expected_peer.clone())));
            let ans = match kind {
                0 => {
                    expected_found_peers.insert(expected_peer.clone());
                    let mut set = BTreeSet::new();
                    set.insert([u8::try_from(idx).unwrap_or(u8::MAX); 32]);
                    Answer::Found(set)
                }
                1 => Answer::NotFound,
                _ => Answer::Failed,
            };
            prop_assert_eq!(search.record_remote(&expected_peer, ans), Ok(()));
        }

        prop_assert_eq!(search.next(20), Ok(Next::Stop(StopReason::Exhausted)));
        prop_assert_eq!(search.remaining_remotes(), 0);

        let outcome = search.outcome();
        prop_assert!(outcome.local_not_found);
        prop_assert!(outcome.not_asked.is_empty());
        prop_assert!(outcome.pending.is_none());
        prop_assert_eq!(outcome.has_gaps(), !outcome.failed_at.is_empty());

        let absent_set: BTreeSet<&str> = outcome.absent_at.iter().map(String::as_str).collect();
        let failed_set: BTreeSet<&str> = outcome.failed_at.iter().map(String::as_str).collect();
        let found_set: BTreeSet<&str> = expected_found_peers.iter().map(String::as_str).collect();

        prop_assert!(absent_set.is_disjoint(&failed_set));
        prop_assert!(absent_set.is_disjoint(&found_set));
        prop_assert!(failed_set.is_disjoint(&found_set));
        prop_assert_eq!(absent_set.len() + failed_set.len() + found_set.len(), eligible_len);
    }

    #[test]
    fn prop_limit_reached_precedes_deadline_and_tracks_local_not_found(
        req_bytes in any::<[u8; 32]>(),
        deadline in 0u64..1000,
        ids in prop::collection::btree_set(arb_result_id(), 1..=5),
    ) {
        let limit = ids.len();
        let p = Plan {
            request_id: RequestId(req_bytes),
            order: vec![String::from("peer-x")],
            skipped: Vec::new(),
        };
        let mut search = Search::new(p, limit, true, deadline);
        prop_assert_eq!(search.record_local(Answer::Found(ids)), Ok(()));

        // Even at now == deadline, LimitReached takes precedence over Deadline.
        prop_assert_eq!(search.next(deadline), Ok(Next::Stop(StopReason::LimitReached)));
        let outcome = search.outcome();
        prop_assert!(!outcome.local_not_found);
        prop_assert_eq!(outcome.not_asked, vec![String::from("peer-x")]);
    }
}

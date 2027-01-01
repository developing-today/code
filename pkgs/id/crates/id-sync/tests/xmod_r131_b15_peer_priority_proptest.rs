//! Property-based tests for `id_sync::federation::slices::b15_peer_priority`
//! (Run 131 audit, Refs #10229, #4406).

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
        scope: "scope-r131".to_owned(),
        policy_version: 1,
        valid_from,
        expires_at,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn plan_eligibility_dedup_priority_and_routing_advice_invariants(
        priorities in prop::array::uniform5(0u32..50u32),
        down_flags in prop::array::uniform5(any::<bool>()),
        now in 100u64..100_000u64,
        req_bytes in any::<[u8; 32]>(),
    ) {
        let names = ["p0", "p1", "p2", "p3", "p4"];
        let mut policies = BTreeMap::new();
        let mut remotes = Vec::new();
        for (idx, name) in names.iter().enumerate() {
            let class = if idx % 2 == 0 {
                PeerClass::FullyTrusted
            } else {
                PeerClass::AcceptSignedFrom
            };
            policies.insert(
                (*name).to_owned(),
                make_policy(name, class, Some(now.saturating_sub(10)), Some(now.saturating_add(100))),
            );
            remotes.push(RemoteEntry {
                peer_id: (*name).to_owned(),
                priority: priorities[idx],
            });
        }
        // Duplicate of p0
        remotes.push(RemoteEntry { peer_id: "p0".to_owned(), priority: 0 });
        // Ineligible peers
        remotes.push(RemoteEntry { peer_id: "no-pol".to_owned(), priority: 0 });
        policies.insert(
            "expired".to_owned(),
            make_policy("expired", PeerClass::FullyTrusted, Some(0), Some(now)),
        );
        remotes.push(RemoteEntry { peer_id: "expired".to_owned(), priority: 0 });
        policies.insert(
            "send-only".to_owned(),
            make_policy("send-only", PeerClass::SendOnly, None, None),
        );
        remotes.push(RemoteEntry { peer_id: "send-only".to_owned(), priority: 0 });
        policies.insert(
            "disabled".to_owned(),
            make_policy("disabled", PeerClass::FullyTrusted, None, None),
        );
        remotes.push(RemoteEntry { peer_id: "disabled".to_owned(), priority: 0 });

        let mut disabled = BTreeSet::new();
        disabled.insert("disabled".to_owned());

        let base_plan = plan(RequestId(req_bytes), &remotes, &policies, &disabled, None, now);
        prop_assert_eq!(base_plan.eligible_count() + base_plan.skipped_count(), remotes.len());
        prop_assert_eq!(base_plan.eligible_count(), 5);
        prop_assert!(!base_plan.is_empty());
        prop_assert!(base_plan.skipped.contains(&("p0".to_owned(), SkipReason::DuplicateEntry)));
        prop_assert!(base_plan.skipped.contains(&("no-pol".to_owned(), SkipReason::NoPolicy)));
        prop_assert!(base_plan.skipped.contains(&("expired".to_owned(), SkipReason::PolicyNotInForce)));
        prop_assert!(base_plan.skipped.contains(&("send-only".to_owned(), SkipReason::ClassForbidsQuery)));
        prop_assert!(base_plan.skipped.contains(&("disabled".to_owned(), SkipReason::Disabled)));

        // Base order sorted by (priority, list_position)
        let mut expected_base: Vec<(u32, usize, String)> = (0..5)
            .map(|i| (priorities[i], i, names[i].to_owned()))
            .collect();
        expected_base.sort();
        let expected_base_order: Vec<String> = expected_base.into_iter().map(|(_, _, p)| p).collect();
        prop_assert_eq!(base_plan.order.clone(), expected_base_order);

        // Routing advice partitions down peers after up peers without changing eligibility
        let mut advice = RoutingAdvice::default();
        for (i, flag) in down_flags.iter().enumerate() {
            if *flag {
                advice.down.insert(names[i].to_owned());
            }
        }
        let advised = plan(RequestId(req_bytes), &remotes, &policies, &disabled, Some(&advice), now);
        prop_assert_eq!(advised.skipped, base_plan.skipped);
        let base_set: BTreeSet<String> = base_plan.order.iter().cloned().collect();
        let adv_set: BTreeSet<String> = advised.order.iter().cloned().collect();
        prop_assert_eq!(adv_set, base_set);

        let mut seen_down = false;
        for peer in &advised.order {
            let is_down = advice.down.contains(peer);
            if is_down {
                seen_down = true;
            } else {
                prop_assert!(!seen_down);
            }
        }
    }

    #[test]
    fn search_local_first_dedup_and_limit_stop_invariants(
        local_raw in proptest::collection::vec(0u8..8u8, 0..4),
        r1_raw in proptest::collection::vec(0u8..8u8, 0..4),
        r2_raw in proptest::collection::vec(0u8..8u8, 0..4),
        limit in 1usize..6usize,
        stop_at_limit in any::<bool>(),
        now in 100u64..10_000u64,
    ) {
        let to_set = |v: Vec<u8>| -> BTreeSet<[u8; 32]> { v.into_iter().map(|b| [b; 32]).collect() };
        let local_ids = to_set(local_raw);
        let r1_ids = to_set(r1_raw);
        let r2_ids = to_set(r2_raw);

        let p = id_sync::federation::slices::b15_peer_priority::Plan {
            request_id: RequestId([1u8; 32]),
            order: vec!["r1".to_owned(), "r2".to_owned()],
            skipped: Vec::new(),
        };
        let mut search = Search::new(p, limit, stop_at_limit, now.saturating_add(1_000));
        prop_assert_eq!(search.next(now), Err(SearchError::LocalNotFirst));
        prop_assert_eq!(search.record_remote("r1", Answer::NotFound), Err(SearchError::NotAsked));

        prop_assert_eq!(search.record_local(Answer::Found(local_ids.clone())), Ok(()));
        prop_assert_eq!(search.record_local(Answer::NotFound), Err(SearchError::LocalAlreadyAnswered));

        let mut expected_union = local_ids;
        let stop_reason = loop {
            match search.next(now) {
                Ok(Next::Ask(peer)) => {
                    let ans = if peer == "r1" {
                        expected_union.extend(r1_ids.iter().copied());
                        Answer::Found(r1_ids.clone())
                    } else {
                        expected_union.extend(r2_ids.iter().copied());
                        Answer::Found(r2_ids.clone())
                    };
                    prop_assert_eq!(search.record_remote(&peer, ans), Ok(()));
                }
                Ok(Next::Stop(reason)) => break reason,
                Err(_) => return Err(TestCaseError::fail("unexpected search error")),
            }
        };

        let outcome = search.outcome();
        prop_assert!(outcome.is_stopped());
        prop_assert_eq!(outcome.result_count(), expected_union.len());
        if stop_at_limit && outcome.result_count() >= limit {
            prop_assert_eq!(stop_reason, StopReason::LimitReached);
        } else {
            prop_assert_eq!(stop_reason, StopReason::Exhausted);
            prop_assert_eq!(search.remaining_remotes(), 0);
        }
        for sources in outcome.results.values() {
            prop_assert!(!sources.is_empty());
        }
    }

    #[test]
    fn search_deadline_moves_pending_remote_to_failed_and_tracks_gaps(
        now in 100u64..10_000u64,
        delta in 1u64..500u64,
    ) {
        let deadline = now.saturating_add(delta);
        let p = id_sync::federation::slices::b15_peer_priority::Plan {
            request_id: RequestId([2u8; 32]),
            order: vec!["a".to_owned(), "b".to_owned(), "c".to_owned()],
            skipped: Vec::new(),
        };
        let mut search = Search::new(p, 10, true, deadline);
        prop_assert_eq!(search.record_local(Answer::NotFound), Ok(()));
        prop_assert_eq!(search.next(now), Ok(Next::Ask("a".to_owned())));
        prop_assert_eq!(search.next(now), Ok(Next::Ask("a".to_owned())));
        prop_assert_eq!(search.record_remote("a", Answer::NotFound), Ok(()));
        prop_assert_eq!(search.next(now), Ok(Next::Ask("b".to_owned())));
        prop_assert_eq!(search.next(deadline), Ok(Next::Stop(StopReason::Deadline)));
        prop_assert!(search.is_stopped());

        let outcome = search.outcome();
        prop_assert!(outcome.local_not_found);
        prop_assert_eq!(&outcome.absent_at, &vec!["a".to_owned()]);
        prop_assert_eq!(&outcome.failed_at, &vec!["b".to_owned()]);
        prop_assert_eq!(&outcome.pending, &None);
        prop_assert_eq!(&outcome.not_asked, &vec!["c".to_owned()]);
        prop_assert!(outcome.has_gaps());
        prop_assert_eq!(Source::Local < Source::Remote("a".to_owned()), true);
    }
}

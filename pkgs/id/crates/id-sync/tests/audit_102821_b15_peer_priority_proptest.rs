//! Property-based tests for `id_sync::federation::slices::b15_peer_priority` (#10229).
//!
//! Covers `plan` deterministic priority/position ordering, duplicate and policy
//! skip reasons, `RoutingAdvice` down-peer demotion without dropping or
//! promoting peers, and `Search` local-first enforcement, cross-source result
//! deduplication, limit/exhausted/deadline stopping, and per-peer gap reporting.

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b15_peer_priority::{
    Answer, Next, RemoteEntry, ResultId, RoutingAdvice, Search, SearchError, SkipReason, Source,
    StopReason, plan,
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
        scope: "default".to_owned(),
        policy_version: 1,
        valid_from,
        expires_at,
    }
}

proptest! {
    #[test]
    fn plan_orders_by_priority_then_position_and_skips_duplicates(
        req_bytes in any::<[u8; 32]>(),
        priorities in prop::collection::vec(0u32..=20, 1..=8),
    ) {
        let mut remotes = Vec::new();
        let mut policies = BTreeMap::new();
        for (idx, &prio) in priorities.iter().enumerate() {
            let id = format!("peer-{idx:02}");
            remotes.push(RemoteEntry {
                peer_id: id.clone(),
                priority: prio,
            });
            policies.insert(
                id.clone(),
                make_policy(&id, PeerClass::FullyTrusted, None, None),
            );
        }
        // Duplicate the first entry at the end.
        if let Some(first) = remotes.first().cloned() {
            remotes.push(first);
        }

        let disabled = BTreeSet::new();
        let p = plan(RequestId(req_bytes), &remotes, &policies, &disabled, None, 100);
        prop_assert_eq!(p.eligible_count(), priorities.len());
        prop_assert_eq!(p.skipped_count(), 1);
        prop_assert_eq!(p.skipped[0].1, SkipReason::DuplicateEntry);

        let mut expected: Vec<(u32, usize, String)> = priorities
            .iter()
            .enumerate()
            .map(|(idx, &prio)| (prio, idx, format!("peer-{idx:02}")))
            .collect();
        expected.sort_by_key(|(prio, idx, _)| (*prio, *idx));
        let expected_order: Vec<String> = expected.into_iter().map(|(_, _, id)| id).collect();
        prop_assert_eq!(p.order, expected_order);
    }

    #[test]
    fn plan_enforces_policy_class_validity_disabled_and_routing_advice(
        req_bytes in any::<[u8; 32]>(),
        now in 100u64..=10_000,
        down_mask in prop::collection::vec(any::<bool>(), 4..=4),
    ) {
        let remotes = vec![
            RemoteEntry { peer_id: "ok-0".to_owned(), priority: 10 },
            RemoteEntry { peer_id: "ok-1".to_owned(), priority: 5 },
            RemoteEntry { peer_id: "ok-2".to_owned(), priority: 10 },
            RemoteEntry { peer_id: "ok-3".to_owned(), priority: 1 },
            RemoteEntry { peer_id: "no-pol".to_owned(), priority: 0 },
            RemoteEntry { peer_id: "expired-pol".to_owned(), priority: 0 },
            RemoteEntry { peer_id: "send-only".to_owned(), priority: 0 },
            RemoteEntry { peer_id: "disabled-peer".to_owned(), priority: 0 },
        ];
        let mut policies = BTreeMap::new();
        for i in 0..4 {
            let id = format!("ok-{i}");
            let class = if i % 2 == 0 {
                PeerClass::FullyTrusted
            } else {
                PeerClass::AcceptSignedFrom
            };
            policies.insert(id.clone(), make_policy(&id, class, Some(0), Some(now + 10)));
        }
        policies.insert(
            "expired-pol".to_owned(),
            make_policy("expired-pol", PeerClass::FullyTrusted, Some(0), Some(now)),
        );
        policies.insert(
            "send-only".to_owned(),
            make_policy("send-only", PeerClass::SendOnly, None, None),
        );
        policies.insert(
            "disabled-peer".to_owned(),
            make_policy("disabled-peer", PeerClass::FullyTrusted, None, None),
        );

        let mut disabled = BTreeSet::new();
        disabled.insert("disabled-peer".to_owned());

        let mut advice = RoutingAdvice::default();
        for (i, &is_down) in down_mask.iter().enumerate() {
            if is_down {
                advice.down.insert(format!("ok-{i}"));
            }
        }
        // Mentioning an ineligible peer in advice must never promote it.
        advice.down.insert("no-pol".to_owned());

        let p = plan(
            RequestId(req_bytes),
            &remotes,
            &policies,
            &disabled,
            Some(&advice),
            now,
        );
        prop_assert_eq!(p.eligible_count(), 4);
        prop_assert_eq!(p.skipped_count(), 4);
        prop_assert_eq!(
            p.skipped,
            vec![
                ("no-pol".to_owned(), SkipReason::NoPolicy),
                ("expired-pol".to_owned(), SkipReason::PolicyNotInForce),
                ("send-only".to_owned(), SkipReason::ClassForbidsQuery),
                ("disabled-peer".to_owned(), SkipReason::Disabled),
            ]
        );

        // Every up peer precedes every down peer in p.order.
        let mut seen_down = false;
        for peer in &p.order {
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
    fn search_enforces_local_first_deduplicates_results_and_respects_limit(
        req_bytes in any::<[u8; 32]>(),
        r1 in any::<ResultId>(),
        r2 in any::<ResultId>(),
        deadline in 50u64..=5_000,
    ) {
        prop_assume!(r1 != r2);
        let p = id_sync::federation::slices::b15_peer_priority::Plan {
            request_id: RequestId(req_bytes),
            order: vec!["p1".to_owned(), "p2".to_owned(), "p3".to_owned()],
            skipped: Vec::new(),
        };
        let mut search = Search::new(p, 2, true, deadline);

        // Calling next before record_local fails with LocalNotFirst.
        prop_assert_eq!(search.next(0), Err(SearchError::LocalNotFirst));

        // Local finds r1; second record_local fails.
        let mut local_set = BTreeSet::new();
        local_set.insert(r1);
        prop_assert_eq!(search.record_local(Answer::Found(local_set.clone())), Ok(()));
        prop_assert_eq!(
            search.record_local(Answer::NotFound),
            Err(SearchError::LocalAlreadyAnswered)
        );
        prop_assert_eq!(search.result_count(), 1);

        // Ask p1; answering for wrong peer returns NotAsked.
        prop_assert_eq!(search.next(10), Ok(Next::Ask("p1".to_owned())));
        prop_assert_eq!(
            search.record_remote("p2", Answer::NotFound),
            Err(SearchError::NotAsked)
        );
        // p1 returns duplicate r1 -> still only 1 distinct result, so limit not yet reached.
        prop_assert_eq!(search.record_remote("p1", Answer::Found(local_set)), Ok(()));
        prop_assert_eq!(search.result_count(), 1);
        prop_assert_eq!(
            search.outcome().results.get(&r1).map(BTreeSet::len),
            Some(2)
        );

        // Ask p2; p2 returns r2 -> distinct count hits 2 -> LimitReached, p3 not asked.
        prop_assert_eq!(search.next(20), Ok(Next::Ask("p2".to_owned())));
        let mut p2_set = BTreeSet::new();
        p2_set.insert(r2);
        prop_assert_eq!(search.record_remote("p2", Answer::Found(p2_set)), Ok(()));
        prop_assert_eq!(search.next(25), Ok(Next::Stop(StopReason::LimitReached)));

        let out = search.outcome();
        prop_assert!(out.is_stopped());
        prop_assert_eq!(out.stopped, Some(StopReason::LimitReached));
        prop_assert_eq!(out.result_count(), 2);
        prop_assert_eq!(&out.not_asked, &vec!["p3".to_owned()]);
        prop_assert!(out.has_gaps());
        prop_assert!(out
            .results
            .get(&r1)
            .is_some_and(|s| s.contains(&Source::Local) && s.contains(&Source::Remote("p1".to_owned()))));
    }

    #[test]
    fn search_records_absent_and_deadline_marks_pending_failed(
        req_bytes in any::<[u8; 32]>(),
        deadline in 10u64..=1_000,
    ) {
        let p = id_sync::federation::slices::b15_peer_priority::Plan {
            request_id: RequestId(req_bytes),
            order: vec!["p1".to_owned(), "p2".to_owned()],
            skipped: Vec::new(),
        };
        let mut search = Search::new(p, 5, true, deadline);
        prop_assert_eq!(search.record_local(Answer::NotFound), Ok(()));

        // p1 answers NotFound -> recorded in absent_at.
        prop_assert_eq!(search.next(deadline - 1), Ok(Next::Ask("p1".to_owned())));
        prop_assert_eq!(search.record_remote("p1", Answer::NotFound), Ok(()));

        // p2 is asked, then deadline arrives before p2 answers -> p2 becomes failed_at.
        prop_assert_eq!(search.next(deadline - 1), Ok(Next::Ask("p2".to_owned())));
        prop_assert_eq!(search.next(deadline), Ok(Next::Stop(StopReason::Deadline)));

        let out = search.outcome();
        prop_assert!(out.local_not_found);
        prop_assert_eq!(&out.absent_at, &vec!["p1".to_owned()]);
        prop_assert_eq!(&out.failed_at, &vec!["p2".to_owned()]);
        prop_assert_eq!(&out.pending, &None);
        prop_assert_eq!(out.stopped, Some(StopReason::Deadline));
        prop_assert!(out.has_gaps());
    }
}

//! Property-based tests for `id_sync::federation::slices::b15_peer_priority`.
//!
//! Covers deterministic priority and tie-break planning, routing-advice
//! demotion without removal, skip-reason classification, local-first search
//! sequencing, cross-source result deduplication, and deadline/exhaustion stops.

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
        scope: "world".to_owned(),
        policy_version: 1,
        valid_from,
        expires_at,
    }
}

fn arb_id() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn plan_priority_ordering_tiebreak_routing_advice_and_skip_reasons(
        req_id in arb_id(),
        p_a in 0u32..=100,
        p_b in 0u32..=100,
        p_c in 0u32..=100,
        now in 100u64..=10_000,
    ) {
        let remotes = vec![
            RemoteEntry { peer_id: "peer-a".to_owned(), priority: p_a },
            RemoteEntry { peer_id: "peer-b".to_owned(), priority: p_b },
            RemoteEntry { peer_id: "peer-c".to_owned(), priority: p_c },
            RemoteEntry { peer_id: "peer-a".to_owned(), priority: 0 }, // duplicate
            RemoteEntry { peer_id: "peer-nopolicy".to_owned(), priority: 0 },
            RemoteEntry { peer_id: "peer-expired".to_owned(), priority: 0 },
            RemoteEntry { peer_id: "peer-sendonly".to_owned(), priority: 0 },
            RemoteEntry { peer_id: "peer-disabled".to_owned(), priority: 0 },
        ];

        let mut policies = BTreeMap::new();
        policies.insert(
            "peer-a".to_owned(),
            make_policy("peer-a", PeerClass::FullyTrusted, Some(0), Some(now + 100)),
        );
        policies.insert(
            "peer-b".to_owned(),
            make_policy("peer-b", PeerClass::AcceptSignedFrom, Some(0), None),
        );
        policies.insert(
            "peer-c".to_owned(),
            make_policy("peer-c", PeerClass::FullyTrusted, None, None),
        );
        policies.insert(
            "peer-expired".to_owned(),
            make_policy("peer-expired", PeerClass::FullyTrusted, Some(0), Some(now)),
        );
        policies.insert(
            "peer-sendonly".to_owned(),
            make_policy("peer-sendonly", PeerClass::SendOnly, None, None),
        );
        policies.insert(
            "peer-disabled".to_owned(),
            make_policy("peer-disabled", PeerClass::FullyTrusted, None, None),
        );

        let mut disabled = BTreeSet::new();
        disabled.insert("peer-disabled".to_owned());

        let base_plan = plan(RequestId(req_id), &remotes, &policies, &disabled, None, now);
        prop_assert_eq!(base_plan.eligible_count(), 3);
        prop_assert_eq!(base_plan.skipped_count(), 5);
        prop_assert_eq!(
            base_plan.skipped,
            vec![
                ("peer-a".to_owned(), SkipReason::DuplicateEntry),
                ("peer-nopolicy".to_owned(), SkipReason::NoPolicy),
                ("peer-expired".to_owned(), SkipReason::PolicyNotInForce),
                ("peer-sendonly".to_owned(), SkipReason::ClassForbidsQuery),
                ("peer-disabled".to_owned(), SkipReason::Disabled),
            ]
        );

        // Verify deterministic (priority, position) ordering without advice
        let mut expected = vec![
            (p_a, 0usize, "peer-a".to_owned()),
            (p_b, 1usize, "peer-b".to_owned()),
            (p_c, 2usize, "peer-c".to_owned()),
        ];
        expected.sort_by_key(|(prio, pos, _)| (*prio, *pos));
        let expected_order: Vec<String> = expected.into_iter().map(|(_, _, p)| p).collect();
        prop_assert_eq!(&base_plan.order, &expected_order);

        // Routing advice demotes peer-a to the end without removing it
        let mut down = BTreeSet::new();
        down.insert("peer-a".to_owned());
        down.insert("peer-nopolicy".to_owned());
        let advice = RoutingAdvice { down };
        let advised = plan(
            RequestId(req_id),
            &remotes,
            &policies,
            &disabled,
            Some(&advice),
            now,
        );
        prop_assert_eq!(advised.eligible_count(), 3);
        prop_assert_eq!(advised.order.last().map(String::as_str), Some("peer-a"));
    }

    #[test]
    fn search_local_first_dedup_limit_and_stop_invariants(
        req_id in arb_id(),
        r1 in arb_id(),
        r2 in arb_id(),
        now in 10u64..=1_000,
        ttl in 50u64..=1_000,
    ) {
        prop_assume!(r1 != r2);

        let remotes = vec![
            RemoteEntry { peer_id: "p1".to_owned(), priority: 1 },
            RemoteEntry { peer_id: "p2".to_owned(), priority: 2 },
            RemoteEntry { peer_id: "p3".to_owned(), priority: 3 },
        ];
        let mut policies = BTreeMap::new();
        for p in ["p1", "p2", "p3"] {
            policies.insert(
                p.to_owned(),
                make_policy(p, PeerClass::FullyTrusted, None, None),
            );
        }
        let built_plan = plan(
            RequestId(req_id),
            &remotes,
            &policies,
            &BTreeSet::new(),
            None,
            now,
        );

        let mut search = Search::new(built_plan, 2, true, now + ttl);

        // Local must answer first
        prop_assert_eq!(search.next(now), Err(SearchError::LocalNotFirst));
        prop_assert_eq!(
            search.record_remote("p1", Answer::NotFound),
            Err(SearchError::NotAsked)
        );

        let mut local_ids = BTreeSet::new();
        local_ids.insert(r1);
        prop_assert_eq!(search.record_local(Answer::Found(local_ids)), Ok(()));
        prop_assert_eq!(
            search.record_local(Answer::NotFound),
            Err(SearchError::LocalAlreadyAnswered)
        );
        prop_assert_eq!(search.result_count(), 1);

        // Ask p1; answering with duplicate r1 still keeps result_count == 1
        prop_assert_eq!(search.next(now + 1), Ok(Next::Ask("p1".to_owned())));
        prop_assert_eq!(
            search.record_remote("p2", Answer::NotFound),
            Err(SearchError::NotAsked)
        );
        let mut dup_ids = BTreeSet::new();
        dup_ids.insert(r1);
        prop_assert_eq!(search.record_remote("p1", Answer::Found(dup_ids)), Ok(()));
        prop_assert_eq!(search.result_count(), 1);

        // Ask p2; answering with r2 reaches limit == 2 and stops before p3
        prop_assert_eq!(search.next(now + 2), Ok(Next::Ask("p2".to_owned())));
        let mut new_ids = BTreeSet::new();
        new_ids.insert(r2);
        prop_assert_eq!(search.record_remote("p2", Answer::Found(new_ids)), Ok(()));
        prop_assert_eq!(search.next(now + 3), Ok(Next::Stop(StopReason::LimitReached)));

        let outcome = search.outcome();
        prop_assert!(outcome.is_stopped());
        prop_assert_eq!(outcome.result_count(), 2);
        prop_assert_eq!(outcome.not_asked, vec!["p3".to_owned()]);
        if let Some(sources) = outcome.results.get(&r1) {
            prop_assert!(sources.contains(&Source::Local));
            prop_assert!(sources.contains(&Source::Remote("p1".to_owned())));
        } else {
            prop_assert!(false, "r1 missing from outcome");
        }
    }

    #[test]
    fn search_deadline_pending_failure_and_exhaustion_invariants(
        req_id in arb_id(),
        now in 10u64..=1_000,
        ttl in 10u64..=1_000,
    ) {
        let remotes = vec![
            RemoteEntry { peer_id: "p1".to_owned(), priority: 1 },
            RemoteEntry { peer_id: "p2".to_owned(), priority: 2 },
        ];
        let mut policies = BTreeMap::new();
        for p in ["p1", "p2"] {
            policies.insert(
                p.to_owned(),
                make_policy(p, PeerClass::AcceptSignedFrom, None, None),
            );
        }
        let plan_a = plan(
            RequestId(req_id),
            &remotes,
            &policies,
            &BTreeSet::new(),
            None,
            now,
        );
        let plan_b = plan_a.clone();

        // Case A: deadline passes while p1 is pending -> p1 moves to failed_at, p2 in not_asked
        let deadline = now + ttl;
        let mut s_deadline = Search::new(plan_a, 5, true, deadline);
        prop_assert_eq!(s_deadline.record_local(Answer::NotFound), Ok(()));
        prop_assert_eq!(s_deadline.next(now), Ok(Next::Ask("p1".to_owned())));
        prop_assert_eq!(s_deadline.next(deadline), Ok(Next::Stop(StopReason::Deadline)));
        let out_a = s_deadline.outcome();
        prop_assert!(out_a.local_not_found);
        prop_assert_eq!(&out_a.failed_at, &vec!["p1".to_owned()]);
        prop_assert_eq!(&out_a.not_asked, &vec!["p2".to_owned()]);
        prop_assert_eq!(out_a.pending.as_ref(), None);
        prop_assert!(out_a.has_gaps());

        // Case B: all remotes answer NotFound before deadline -> Exhausted with no gaps
        let mut s_exhaust = Search::new(plan_b, 5, true, deadline);
        prop_assert_eq!(s_exhaust.record_local(Answer::NotFound), Ok(()));
        prop_assert_eq!(s_exhaust.next(now), Ok(Next::Ask("p1".to_owned())));
        prop_assert_eq!(s_exhaust.record_remote("p1", Answer::NotFound), Ok(()));
        prop_assert_eq!(s_exhaust.next(now), Ok(Next::Ask("p2".to_owned())));
        prop_assert_eq!(s_exhaust.record_remote("p2", Answer::NotFound), Ok(()));
        prop_assert_eq!(s_exhaust.next(now), Ok(Next::Stop(StopReason::Exhausted)));
        let out_b = s_exhaust.outcome();
        prop_assert_eq!(&out_b.absent_at, &vec!["p1".to_owned(), "p2".to_owned()]);
        prop_assert!(out_b.failed_at.is_empty());
        prop_assert!(out_b.not_asked.is_empty());
        prop_assert!(!out_b.has_gaps());
    }
}

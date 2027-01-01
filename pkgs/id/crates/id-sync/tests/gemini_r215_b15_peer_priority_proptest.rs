//! Property-based tests for `id_sync::federation::slices::b15_peer_priority`
//! (Refs #10229, Refs #9110, Refs #9144).
//!
//! Verifies deterministic `(priority, position)` ordering in `plan`,
//! opt-in `RoutingAdvice` demotion of down peers without dropping or adding
//! peers, skip-reason classification (duplicate, missing policy, expired
//! policy, disabled), and `Search` state-machine invariants (local-first
//! enforcement, cross-source result deduplication, limit stopping, and
//! deadline stopping).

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
        scope: "default".to_owned(),
        policy_version: 1,
        valid_from,
        expires_at,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(40))]

    #[test]
    fn plan_orders_by_priority_then_position_and_defers_down_advice(
        req_id in proptest::array::uniform32(any::<u8>()),
        priorities in proptest::collection::vec(0u32..10, 1..=6),
        down_mask in any::<u8>(),
        now in 100u64..10_000,
    ) {
        let mut remotes = Vec::new();
        let mut policies = BTreeMap::new();
        let mut down_set = BTreeSet::new();

        for (idx, prio) in priorities.iter().copied().enumerate() {
            let peer_id = format!("peer-{idx}");
            remotes.push(RemoteEntry {
                peer_id: peer_id.clone(),
                priority: prio,
            });
            let class = if idx % 2 == 0 {
                PeerClass::FullyTrusted
            } else {
                PeerClass::AcceptSignedFrom
            };
            policies.insert(
                peer_id.clone(),
                make_policy(&peer_id, class, Some(0), Some(now + 100)),
            );
            if ((down_mask >> (idx % 8)) & 1) == 1 {
                down_set.insert(peer_id);
            }
        }

        let disabled = BTreeSet::new();
        let p_plain = plan(RequestId(req_id), &remotes, &policies, &disabled, None, now);
        prop_assert_eq!(p_plain.request_id, RequestId(req_id));
        prop_assert_eq!(p_plain.eligible_count(), remotes.len());
        prop_assert_eq!(p_plain.skipped_count(), 0);

        let mut expected_plain: Vec<(u32, usize, String)> = remotes
            .iter()
            .enumerate()
            .map(|(pos, e)| (e.priority, pos, e.peer_id.clone()))
            .collect();
        expected_plain.sort_by_key(|(prio, pos, _)| (*prio, *pos));
        let expected_plain_ids: Vec<String> =
            expected_plain.into_iter().map(|(_, _, id)| id).collect();
        prop_assert_eq!(&p_plain.order, &expected_plain_ids);

        // With routing advice: same exact peer set, non-down peers strictly precede down peers.
        let advice = RoutingAdvice {
            down: down_set.clone(),
        };
        let p_advised = plan(RequestId(req_id), &remotes, &policies, &disabled, Some(&advice), now);
        prop_assert_eq!(p_advised.eligible_count(), p_plain.eligible_count());
        prop_assert_eq!(
            p_advised.order.iter().cloned().collect::<BTreeSet<_>>(),
            p_plain.order.iter().cloned().collect::<BTreeSet<_>>()
        );

        let mut seen_down = false;
        for peer in &p_advised.order {
            if down_set.contains(peer) {
                seen_down = true;
            } else {
                prop_assert!(!seen_down);
            }
        }
    }

    #[test]
    fn plan_classifies_skip_reasons_accurately(
        req_id in proptest::array::uniform32(any::<u8>()),
        now in 500u64..10_000,
    ) {
        let remotes = vec![
            RemoteEntry { peer_id: "ok".to_owned(), priority: 1 },
            RemoteEntry { peer_id: "ok".to_owned(), priority: 2 },
            RemoteEntry { peer_id: "missing".to_owned(), priority: 1 },
            RemoteEntry { peer_id: "expired".to_owned(), priority: 1 },
            RemoteEntry { peer_id: "disabled".to_owned(), priority: 1 },
        ];

        let mut policies = BTreeMap::new();
        policies.insert("ok".to_owned(), make_policy("ok", PeerClass::FullyTrusted, Some(0), Some(now + 10)));
        policies.insert("expired".to_owned(), make_policy("expired", PeerClass::FullyTrusted, Some(0), Some(now)));
        policies.insert("disabled".to_owned(), make_policy("disabled", PeerClass::AcceptSignedFrom, Some(0), None));

        let mut disabled = BTreeSet::new();
        disabled.insert("disabled".to_owned());

        let result = plan(RequestId(req_id), &remotes, &policies, &disabled, None, now);
        prop_assert_eq!(result.order, vec!["ok".to_owned()]);
        prop_assert_eq!(
            result.skipped,
            vec![
                ("ok".to_owned(), SkipReason::DuplicateEntry),
                ("missing".to_owned(), SkipReason::NoPolicy),
                ("expired".to_owned(), SkipReason::PolicyNotInForce),
                ("disabled".to_owned(), SkipReason::Disabled),
            ]
        );
    }

    #[test]
    fn search_enforces_local_first_deduplicates_results_and_respects_limit_and_deadline(
        req_id in proptest::array::uniform32(any::<u8>()),
        shared_id in proptest::array::uniform32(any::<u8>()),
        remote_only_id in proptest::array::uniform32(any::<u8>()),
        now in 100u64..5_000,
        deadline_delta in 10u64..1_000,
    ) {
        prop_assume!(shared_id != remote_only_id);
        let deadline = now + deadline_delta;

        let remotes = vec![
            RemoteEntry { peer_id: "p1".to_owned(), priority: 1 },
            RemoteEntry { peer_id: "p2".to_owned(), priority: 2 },
            RemoteEntry { peer_id: "p3".to_owned(), priority: 3 },
        ];
        let mut policies = BTreeMap::new();
        for p in ["p1", "p2", "p3"] {
            policies.insert(p.to_owned(), make_policy(p, PeerClass::FullyTrusted, None, None));
        }
        let p = plan(RequestId(req_id), &remotes, &policies, &BTreeSet::new(), None, now);

        // 1. Local-first and limit-reached with deduplication.
        let mut search = Search::new(p.clone(), 2, true, deadline);
        prop_assert_eq!(search.next(now), Err(SearchError::LocalNotFirst));

        let mut local_set = BTreeSet::new();
        local_set.insert(shared_id);
        prop_assert_eq!(search.record_local(Answer::Found(local_set)), Ok(()));
        prop_assert_eq!(search.record_local(Answer::NotFound), Err(SearchError::LocalAlreadyAnswered));
        prop_assert_eq!(search.result_count(), 1);

        // Wrong remote refused before being asked.
        prop_assert_eq!(search.record_remote("p2", Answer::NotFound), Err(SearchError::NotAsked));

        // Ask p1: returns shared_id (deduplicated) + remote_only_id -> reaches limit 2.
        prop_assert_eq!(search.next(now), Ok(Next::Ask("p1".to_owned())));
        let mut p1_set = BTreeSet::new();
        p1_set.insert(shared_id);
        p1_set.insert(remote_only_id);
        prop_assert_eq!(search.record_remote("p1", Answer::Found(p1_set)), Ok(()));
        prop_assert_eq!(search.result_count(), 2);

        prop_assert_eq!(search.next(now), Ok(Next::Stop(StopReason::LimitReached)));
        prop_assert!(search.is_stopped());

        let outcome = search.outcome();
        prop_assert_eq!(outcome.result_count(), 2);
        prop_assert_eq!(outcome.stopped, Some(StopReason::LimitReached));
        let shared_sources = outcome.results.get(&shared_id);
        let mut expected_sources = BTreeSet::new();
        expected_sources.insert(Source::Local);
        expected_sources.insert(Source::Remote("p1".to_owned()));
        prop_assert_eq!(shared_sources, Some(&expected_sources));

        // 2. Deadline stop when now >= deadline.
        let mut dl_search = Search::new(p, 10, true, deadline);
        prop_assert_eq!(dl_search.record_local(Answer::NotFound), Ok(()));
        prop_assert_eq!(dl_search.next(deadline), Ok(Next::Stop(StopReason::Deadline)));
        prop_assert_eq!(dl_search.outcome().stopped, Some(StopReason::Deadline));
    }
}

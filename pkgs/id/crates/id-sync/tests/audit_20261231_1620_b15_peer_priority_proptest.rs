//! Property-based tests for `b15_peer_priority` deterministic planning,
//! routing-advice deprioritization, local-first `Search` state machine,
//! result deduplication across sources, and absence/failure/deadline gaps.
//!
//! Refs #4406, #25105.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b15_peer_priority::{
    Answer, Next, Plan, RemoteEntry, RoutingAdvice, Search, SearchError, SkipReason, Source,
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
        scope: "fleet-1".to_owned(),
        policy_version: 1,
        valid_from,
        expires_at,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `plan` orders eligible remotes by ascending priority with list-position
    /// tie-breaking and classifies every ineligible entry under its exact `SkipReason`.
    #[test]
    fn plan_orders_by_priority_with_stable_ties_and_skips_ineligible(
        req_bytes in any::<[u8; 32]>(),
        p_a in 0u32..5,
        p_b in 0u32..5,
        p_c in 0u32..5,
        now in 100u64..10_000,
    ) {
        let mut policies = BTreeMap::new();
        policies.insert("p-a".to_owned(), make_policy("p-a", PeerClass::FullyTrusted, Some(0), Some(now + 100)));
        policies.insert("p-b".to_owned(), make_policy("p-b", PeerClass::AcceptSignedFrom, Some(0), Some(now + 100)));
        policies.insert("p-c".to_owned(), make_policy("p-c", PeerClass::FullyTrusted, None, None));
        policies.insert("p-expired".to_owned(), make_policy("p-expired", PeerClass::FullyTrusted, Some(0), Some(now)));
        policies.insert("p-sendonly".to_owned(), make_policy("p-sendonly", PeerClass::SendOnly, None, None));
        policies.insert("p-disabled".to_owned(), make_policy("p-disabled", PeerClass::FullyTrusted, None, None));

        let disabled = BTreeSet::from(["p-disabled".to_owned()]);
        let remotes = vec![
            RemoteEntry { peer_id: "p-a".to_owned(), priority: p_a },
            RemoteEntry { peer_id: "p-nopol".to_owned(), priority: 0 },
            RemoteEntry { peer_id: "p-b".to_owned(), priority: p_b },
            RemoteEntry { peer_id: "p-expired".to_owned(), priority: 0 },
            RemoteEntry { peer_id: "p-sendonly".to_owned(), priority: 0 },
            RemoteEntry { peer_id: "p-disabled".to_owned(), priority: 0 },
            RemoteEntry { peer_id: "p-a".to_owned(), priority: 0 }, // duplicate
            RemoteEntry { peer_id: "p-c".to_owned(), priority: p_c },
        ];

        let out = plan(RequestId(req_bytes), &remotes, &policies, &disabled, None, now);
        prop_assert_eq!(out.eligible_count(), 3);
        prop_assert_eq!(out.skipped_count(), 5);
        prop_assert_eq!(
            out.skipped,
            vec![
                ("p-nopol".to_owned(), SkipReason::NoPolicy),
                ("p-expired".to_owned(), SkipReason::PolicyNotInForce),
                ("p-sendonly".to_owned(), SkipReason::ClassForbidsQuery),
                ("p-disabled".to_owned(), SkipReason::Disabled),
                ("p-a".to_owned(), SkipReason::DuplicateEntry),
            ]
        );

        let mut expected = vec![
            (p_a, 0usize, "p-a".to_owned()),
            (p_b, 2usize, "p-b".to_owned()),
            (p_c, 7usize, "p-c".to_owned()),
        ];
        expected.sort_by_key(|(prio, pos, _)| (*prio, *pos));
        let expected_order: Vec<String> = expected.into_iter().map(|(_, _, id)| id).collect();
        prop_assert_eq!(out.order, expected_order);
    }

    /// `RoutingAdvice` moves reported-down eligible peers after non-down peers
    /// while preserving relative priority order, never drops an eligible peer,
    /// and never admits an ineligible peer.
    #[test]
    fn plan_routing_advice_deprioritizes_down_peers_without_removing_or_admitting(
        req_bytes in any::<[u8; 32]>(),
        p_a in 0u32..5,
        p_b in 0u32..5,
        p_c in 0u32..5,
        down_a in any::<bool>(),
        down_b in any::<bool>(),
    ) {
        let mut policies = BTreeMap::new();
        for id in ["p-a", "p-b", "p-c"] {
            policies.insert(id.to_owned(), make_policy(id, PeerClass::FullyTrusted, None, None));
        }
        let remotes = vec![
            RemoteEntry { peer_id: "p-a".to_owned(), priority: p_a },
            RemoteEntry { peer_id: "p-b".to_owned(), priority: p_b },
            RemoteEntry { peer_id: "p-c".to_owned(), priority: p_c },
        ];
        let mut down = BTreeSet::new();
        if down_a {
            down.insert("p-a".to_owned());
        }
        if down_b {
            down.insert("p-b".to_owned());
        }
        // Including an unknown peer in advice.down must not admit it.
        down.insert("p-ghost".to_owned());
        let advice = RoutingAdvice { down: down.clone() };

        let without = plan(RequestId(req_bytes), &remotes, &policies, &BTreeSet::new(), None, 100);
        let with = plan(RequestId(req_bytes), &remotes, &policies, &BTreeSet::new(), Some(&advice), 100);

        // Same eligible set, no removals and no ghost admissions.
        let set_without: BTreeSet<_> = without.order.iter().cloned().collect();
        let set_with: BTreeSet<_> = with.order.iter().cloned().collect();
        prop_assert_eq!(set_without, set_with);
        prop_assert!(!with.order.contains(&"p-ghost".to_owned()));

        // Every non-down peer precedes every down peer in `with.order`.
        let mut seen_down = false;
        for peer in &with.order {
            if down.contains(peer) {
                seen_down = true;
            } else {
                prop_assert!(!seen_down, "non-down peer {peer} appeared after down peer");
            }
        }
    }

    /// `Search` enforces local-first ordering, rejects duplicate local answers,
    /// repeats `Next::Ask(peer)` while pending, and rejects unasked remote answers.
    #[test]
    fn search_enforces_local_first_single_answer_and_not_asked_guard(
        req_bytes in any::<[u8; 32]>(),
        now in 10u64..1_000,
    ) {
        let p = Plan {
            request_id: RequestId(req_bytes),
            order: vec!["peer-1".to_owned(), "peer-2".to_owned()],
            skipped: Vec::new(),
        };
        let mut search = Search::new(p, 5, true, now + 100);

        prop_assert_eq!(search.next(now), Err(SearchError::LocalNotFirst));
        prop_assert_eq!(search.record_remote("peer-1", Answer::NotFound), Err(SearchError::NotAsked));

        prop_assert_eq!(search.record_local(Answer::NotFound), Ok(()));
        prop_assert_eq!(search.record_local(Answer::NotFound), Err(SearchError::LocalAlreadyAnswered));

        // Asking peer-1 repeats until peer-1 answers; peer-2 cannot answer while peer-1 is pending.
        prop_assert_eq!(search.next(now), Ok(Next::Ask("peer-1".to_owned())));
        prop_assert_eq!(search.next(now + 1), Ok(Next::Ask("peer-1".to_owned())));
        prop_assert_eq!(search.record_remote("peer-2", Answer::NotFound), Err(SearchError::NotAsked));
        prop_assert_eq!(search.record_remote("peer-1", Answer::NotFound), Ok(()));
    }

    /// `Search` deduplicates results by `ResultId` across local and remote sources,
    /// preserves all contributing sources, and stops with `StopReason::LimitReached`
    /// once `limit` distinct results are reached.
    #[test]
    fn search_deduplicates_results_across_sources_and_stops_at_limit(
        req_bytes in any::<[u8; 32]>(),
        r1 in any::<[u8; 32]>(),
        r2 in any::<[u8; 32]>(),
        now in 10u64..1_000,
    ) {
        prop_assume!(r1 != r2);
        let p = Plan {
            request_id: RequestId(req_bytes),
            order: vec!["peer-1".to_owned(), "peer-2".to_owned()],
            skipped: Vec::new(),
        };
        let mut search = Search::new(p, 2, true, now + 100);

        // Local finds r1.
        prop_assert_eq!(search.record_local(Answer::Found(BTreeSet::from([r1]))), Ok(()));
        prop_assert_eq!(search.next(now), Ok(Next::Ask("peer-1".to_owned())));

        // peer-1 returns both r1 (duplicate) and r2 (new) -> 2 distinct results total.
        prop_assert_eq!(
            search.record_remote("peer-1", Answer::Found(BTreeSet::from([r1, r2]))),
            Ok(())
        );
        prop_assert_eq!(search.result_count(), 2);
        prop_assert_eq!(search.next(now + 1), Ok(Next::Stop(StopReason::LimitReached)));

        let outcome = search.outcome();
        prop_assert_eq!(outcome.stopped, Some(StopReason::LimitReached));
        prop_assert_eq!(&outcome.not_asked, &vec!["peer-2".to_owned()]);
        prop_assert!(outcome.has_gaps());
        prop_assert_eq!(
            outcome.results.get(&r1),
            Some(&BTreeSet::from([Source::Local, Source::Remote("peer-1".to_owned())]))
        );
        prop_assert_eq!(
            outcome.results.get(&r2),
            Some(&BTreeSet::from([Source::Remote("peer-1".to_owned())]))
        );
    }

    /// `Search` records `NotFound` in `absent_at`, `Failed` in `failed_at`,
    /// moves a pending peer to `failed_at` on `Deadline`, and reports `has_gaps()`
    /// as false only when every remote answered cleanly without stopping early.
    #[test]
    fn search_tracks_absent_failed_and_deadline_expiry_gaps(
        req_bytes in any::<[u8; 32]>(),
        now in 10u64..1_000,
        hit_deadline in any::<bool>(),
    ) {
        let deadline = now + 50;
        let p = Plan {
            request_id: RequestId(req_bytes),
            order: vec!["peer-1".to_owned(), "peer-2".to_owned()],
            skipped: Vec::new(),
        };
        let mut search = Search::new(p, 5, true, deadline);
        prop_assert_eq!(search.record_local(Answer::NotFound), Ok(()));

        prop_assert_eq!(search.next(now), Ok(Next::Ask("peer-1".to_owned())));
        prop_assert_eq!(search.record_remote("peer-1", Answer::NotFound), Ok(()));
        prop_assert_eq!(search.next(now + 1), Ok(Next::Ask("peer-2".to_owned())));

        if hit_deadline {
            // Deadline expires while peer-2 is still pending -> peer-2 moves to failed_at.
            prop_assert_eq!(search.next(deadline), Ok(Next::Stop(StopReason::Deadline)));
            let outcome = search.outcome();
            prop_assert!(outcome.local_not_found);
            prop_assert_eq!(&outcome.absent_at, &vec!["peer-1".to_owned()]);
            prop_assert_eq!(&outcome.failed_at, &vec!["peer-2".to_owned()]);
            prop_assert!(outcome.pending.is_none());
            prop_assert!(outcome.has_gaps());
        } else {
            prop_assert_eq!(search.record_remote("peer-2", Answer::NotFound), Ok(()));
            prop_assert_eq!(search.next(now + 2), Ok(Next::Stop(StopReason::Exhausted)));
            let outcome = search.outcome();
            prop_assert_eq!(&outcome.absent_at, &vec!["peer-1".to_owned(), "peer-2".to_owned()]);
            prop_assert!(outcome.failed_at.is_empty());
            prop_assert!(outcome.not_asked.is_empty());
            prop_assert!(!outcome.has_gaps());
        }
    }
}

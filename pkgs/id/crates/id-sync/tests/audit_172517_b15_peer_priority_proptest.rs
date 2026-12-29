//! Property-based tests for `id_sync::federation::slices::b15_peer_priority` (Run 157, Refs #10229).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b15_peer_priority::{
    Answer, Next, Plan, RemoteEntry, RoutingAdvice, Search, SearchError, SkipReason, Source,
    StopReason, plan,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use id_sync::federation::slices::b31_peer_classes::{PeerClass, PeerPolicy};
use proptest::prelude::*;

fn arb_peer_class() -> impl Strategy<Value = PeerClass> {
    prop_oneof![
        Just(PeerClass::FullyTrusted),
        Just(PeerClass::SendOnly),
        Just(PeerClass::AcceptSignedFrom),
        Just(PeerClass::Unknown),
    ]
}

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
    fn prop_plan_partitions_remotes_by_policy_class_disabled_and_duplicates(
        entries in prop::collection::vec(
            (0u8..8u8, 0u32..10u32, prop::option::of((arb_peer_class(), any::<bool>())), any::<bool>()),
            0..16,
        ),
        now in 100u64..1000u64,
    ) {
        let mut remotes = Vec::with_capacity(entries.len());
        let mut policies: BTreeMap<String, PeerPolicy> = BTreeMap::new();
        let mut disabled: BTreeSet<String> = BTreeSet::new();

        for (peer_num, priority, pol_spec, is_disabled) in entries {
            let pid = format!("peer-{peer_num}");
            remotes.push(RemoteEntry {
                peer_id: pid.clone(),
                priority,
            });
            if !policies.contains_key(&pid) {
                if let Some((class, in_force)) = pol_spec {
                    let (vf, exp) = if in_force {
                        (Some(now - 50), Some(now + 50))
                    } else {
                        (Some(now + 10), Some(now + 50))
                    };
                    policies.insert(pid.clone(), make_policy(&pid, class, vf, exp));
                }
            }
            if is_disabled {
                disabled.insert(pid);
            }
        }

        let p = plan(RequestId([1u8; 32]), &remotes, &policies, &disabled, None, now);
        prop_assert_eq!(p.eligible_count() + p.skipped_count(), remotes.len());
        prop_assert_eq!(p.is_empty(), p.order.is_empty());

        let unique_eligible: BTreeSet<&String> = p.order.iter().collect();
        prop_assert_eq!(unique_eligible.len(), p.order.len());

        for peer in &p.order {
            let pol = policies.get(peer).unwrap();
            prop_assert!(pol.in_force_at(now));
            prop_assert!(matches!(pol.class, PeerClass::FullyTrusted | PeerClass::AcceptSignedFrom));
            prop_assert!(!disabled.contains(peer));
        }

        // Verify duplicate entries are always tagged DuplicateEntry:
        // plan() consults its seen-set before policy, so every occurrence
        // after a peer's first is skipped as DuplicateEntry. The first
        // occurrence is either eligible (no skip) or skipped with a
        // policy reason — and this test's policy map is built across ALL
        // occurrences, so a later occurrence can supply the policy that
        // makes the first one eligible. Per peer, therefore: the skip
        // count is k or k-1 for k occurrences; every skip after the
        // first is DuplicateEntry; and when the first occurrence was
        // eligible (k-1 skips), the first skip is a duplicate's too.
        let mut occurrences: BTreeMap<&str, usize> = BTreeMap::new();
        for entry in &remotes {
            *occurrences.entry(entry.peer_id.as_str()).or_insert(0) += 1;
        }
        for (peer, k) in &occurrences {
            let skips: Vec<&SkipReason> = p
                .skipped
                .iter()
                .filter(|(id, _)| id.as_str() == *peer)
                .map(|(_, reason)| reason)
                .collect();
            prop_assert!(skips.len() == *k || skips.len() + 1 == *k);
            for (idx, reason) in skips.iter().enumerate() {
                if idx > 0 || skips.len() + 1 == *k {
                    prop_assert_eq!(*reason, &SkipReason::DuplicateEntry);
                }
            }
        }
    }

    #[test]
    fn prop_plan_orders_by_priority_then_position_and_advice_demotes_down(
        priorities in prop::collection::vec(0u32..5u32, 1..10),
        down_mask in prop::collection::vec(any::<bool>(), 1..10),
    ) {
        let n = priorities.len().min(down_mask.len());
        let mut remotes = Vec::with_capacity(n);
        let mut policies = BTreeMap::new();
        let mut down = BTreeSet::new();

        for i in 0..n {
            let pid = format!("p-{i}");
            remotes.push(RemoteEntry {
                peer_id: pid.clone(),
                priority: priorities[i],
            });
            policies.insert(
                pid.clone(),
                make_policy(&pid, PeerClass::FullyTrusted, Some(0), Some(1000)),
            );
            if down_mask[i] {
                down.insert(pid);
            }
        }

        let disabled = BTreeSet::new();
        let base_plan = plan(RequestId([2u8; 32]), &remotes, &policies, &disabled, None, 500);
        let advice = RoutingAdvice { down: down.clone() };
        let advised_plan = plan(
            RequestId([2u8; 32]),
            &remotes,
            &policies,
            &disabled,
            Some(&advice),
            500,
        );

        prop_assert_eq!(base_plan.eligible_count(), n);
        prop_assert_eq!(advised_plan.eligible_count(), n);
        prop_assert!(advised_plan.skipped.is_empty());

        let expected_up: Vec<String> = base_plan
            .order
            .iter()
            .filter(|p| !down.contains(*p))
            .cloned()
            .collect();
        let expected_down: Vec<String> = base_plan
            .order
            .iter()
            .filter(|p| down.contains(*p))
            .cloned()
            .collect();
        let mut expected_advised = expected_up;
        expected_advised.extend(expected_down);
        prop_assert_eq!(advised_plan.order, expected_advised);
    }

    #[test]
    fn prop_search_enforces_local_first_dedup_limit_and_exhaustion(
        local_ids in prop::collection::btree_set(0u8..6u8, 0..3),
        remote_a_ids in prop::collection::btree_set(0u8..6u8, 0..3),
        remote_b_ids in prop::collection::btree_set(0u8..6u8, 0..3),
        limit in 1usize..6usize,
        stop_at_limit in any::<bool>(),
    ) {
        let to_set = |s: &BTreeSet<u8>| -> BTreeSet<[u8; 32]> {
            s.iter().map(|&b| [b; 32]).collect()
        };
        let p = Plan {
            request_id: RequestId([3u8; 32]),
            order: vec!["peer-a".to_owned(), "peer-b".to_owned()],
            skipped: Vec::new(),
        };
        let mut search = Search::new(p, limit, stop_at_limit, 100);

        prop_assert_eq!(search.next(10), Err(SearchError::LocalNotFirst));
        prop_assert_eq!(search.record_remote("peer-a", Answer::NotFound), Err(SearchError::NotAsked));

        let local_ans = if local_ids.is_empty() {
            Answer::NotFound
        } else {
            Answer::Found(to_set(&local_ids))
        };
        prop_assert_eq!(search.record_local(local_ans), Ok(()));
        prop_assert_eq!(search.record_local(Answer::NotFound), Err(SearchError::LocalAlreadyAnswered));

        let mut union: BTreeSet<u8> = local_ids.clone();
        let mut step = search.next(20).unwrap();
        if stop_at_limit && union.len() >= limit {
            prop_assert_eq!(step, Next::Stop(StopReason::LimitReached));
        } else {
            prop_assert_eq!(step, Next::Ask("peer-a".to_owned()));
            prop_assert_eq!(search.next(25), Ok(Next::Ask("peer-a".to_owned())));
            prop_assert_eq!(search.record_remote("peer-b", Answer::NotFound), Err(SearchError::NotAsked));
            search
                .record_remote("peer-a", Answer::Found(to_set(&remote_a_ids)))
                .unwrap();
            union.extend(remote_a_ids.iter().copied());

            step = search.next(30).unwrap();
            if stop_at_limit && union.len() >= limit {
                prop_assert_eq!(step, Next::Stop(StopReason::LimitReached));
            } else {
                prop_assert_eq!(step, Next::Ask("peer-b".to_owned()));
                search
                    .record_remote("peer-b", Answer::Found(to_set(&remote_b_ids)))
                    .unwrap();
                union.extend(remote_b_ids.iter().copied());

                let final_step = search.next(40).unwrap();
                if stop_at_limit && union.len() >= limit {
                    prop_assert_eq!(final_step, Next::Stop(StopReason::LimitReached));
                } else {
                    prop_assert_eq!(final_step, Next::Stop(StopReason::Exhausted));
                }
            }
        }

        let outcome = search.outcome();
        prop_assert_eq!(outcome.result_count(), union.len());
        prop_assert!(outcome.is_stopped());
        for &id in &local_ids {
            prop_assert!(outcome.results[&[id; 32]].contains(&Source::Local));
        }
    }

    #[test]
    fn prop_search_deadline_moves_pending_remote_to_failed_and_stops(
        deadline in 50u64..500u64,
        overtime in 0u64..100u64,
    ) {
        let p = Plan {
            request_id: RequestId([4u8; 32]),
            order: vec!["peer-1".to_owned(), "peer-2".to_owned(), "peer-3".to_owned()],
            skipped: Vec::new(),
        };
        let mut search = Search::new(p, 5, true, deadline);
        search.record_local(Answer::NotFound).unwrap();

        prop_assert_eq!(search.next(deadline - 1), Ok(Next::Ask("peer-1".to_owned())));
        prop_assert_eq!(
            search.next(deadline + overtime),
            Ok(Next::Stop(StopReason::Deadline))
        );
        prop_assert_eq!(
            search.next(deadline + overtime + 1),
            Ok(Next::Stop(StopReason::Deadline))
        );

        let outcome = search.outcome();
        prop_assert_eq!(&outcome.failed_at, &vec!["peer-1".to_owned()]);
        prop_assert!(outcome.pending.is_none());
        prop_assert_eq!(
            &outcome.not_asked,
            &vec!["peer-2".to_owned(), "peer-3".to_owned()]
        );
        prop_assert!(outcome.has_gaps());
    }
}

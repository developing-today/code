//! Property-based tests for `id_sync::federation::slices::b15_peer_priority`
//! (Run 171 audit, Refs #10229, #9144).
//!
//! Covers `plan()` eligibility gating, `SkipReason` precedence, duplicate peer
//! suppression, `(is_down, priority, position)` ordering with and without
//! `RoutingAdvice`, and `Search` state-machine invariants (`LocalNotFirst`,
//! `LocalAlreadyAnswered`, `NotAsked`, result deduplication across local and
//! remotes, `NotFound` vs `Failed` tracking, deadline failure of pending peer,
//! and repeat `next()` idempotency).

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b15_peer_priority::{
    Answer, Next, Plan, RemoteEntry, ResultId, RoutingAdvice, Search, SearchError, SkipReason,
    Source, StopReason, plan,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use id_sync::federation::slices::b31_peer_classes::{PeerClass, PeerPolicy};
use proptest::prelude::*;

fn peer_class_strategy() -> impl Strategy<Value = PeerClass> {
    prop_oneof![
        Just(PeerClass::FullyTrusted),
        Just(PeerClass::AcceptSignedFrom),
        Just(PeerClass::SendOnly),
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

fn result_id(byte: u8) -> ResultId {
    [byte; 32]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_plan_gates_eligibility_and_deduplicates_in_list_order(
        raw_remotes in prop::collection::vec((0u8..8u8, 0u32..50u32), 0..=16),
        classes in prop::collection::vec(prop::option::of(peer_class_strategy()), 8..=8),
        in_force_flags in prop::collection::vec(any::<bool>(), 8..=8),
        disabled_flags in prop::collection::vec(any::<bool>(), 8..=8),
        now in 100u64..1_000u64,
    ) {
        let remotes: Vec<RemoteEntry> = raw_remotes
            .iter()
            .map(|&(id, priority)| RemoteEntry {
                peer_id: format!("peer-{id}"),
                priority,
            })
            .collect();

        let mut policies = BTreeMap::new();
        let mut disabled = BTreeSet::new();
        for idx in 0..8usize {
            let peer_id = format!("peer-{idx}");
            if let Some(class) = classes[idx] {
                let (valid_from, expires_at) = if in_force_flags[idx] {
                    (Some(now.saturating_sub(10)), Some(now.saturating_add(10)))
                } else {
                    (Some(now.saturating_add(1)), None)
                };
                policies.insert(
                    peer_id.clone(),
                    make_policy(&peer_id, class, valid_from, expires_at),
                );
            }
            if disabled_flags[idx] {
                disabled.insert(peer_id);
            }
        }

        let req_id = RequestId([7u8; 32]);
        let planned = plan(req_id, &remotes, &policies, &disabled, None, now);

        prop_assert_eq!(planned.request_id, req_id);
        prop_assert_eq!(planned.eligible_count() + planned.skipped_count(), remotes.len());
        prop_assert_eq!(planned.is_empty(), planned.order.is_empty());

        // Every peer in `order` is unique.
        let unique_order: BTreeSet<&String> = planned.order.iter().collect();
        prop_assert_eq!(unique_order.len(), planned.order.len());

        // Independently verify exact SkipReason precedence in input list order.
        let mut seen = BTreeSet::new();
        let mut expected_skipped = Vec::new();
        for entry in &remotes {
            let reason = if !seen.insert(entry.peer_id.as_str()) {
                Some(SkipReason::DuplicateEntry)
            } else {
                match policies.get(&entry.peer_id) {
                    None => Some(SkipReason::NoPolicy),
                    Some(p) if !p.in_force_at(now) => Some(SkipReason::PolicyNotInForce),
                    Some(p)
                        if !matches!(
                            p.class,
                            PeerClass::FullyTrusted | PeerClass::AcceptSignedFrom
                        ) =>
                    {
                        Some(SkipReason::ClassForbidsQuery)
                    }
                    Some(_) if disabled.contains(&entry.peer_id) => Some(SkipReason::Disabled),
                    Some(_) => None,
                }
            };
            if let Some(reason) = reason {
                expected_skipped.push((entry.peer_id.clone(), reason));
            }
        }
        prop_assert_eq!(planned.skipped, expected_skipped);
    }

    #[test]
    fn prop_plan_priority_and_routing_advice_ordering_invariants(
        priorities in prop::collection::vec(0u32..5u32, 1..=10),
        down_flags in prop::collection::vec(any::<bool>(), 1..=10),
    ) {
        let count = priorities.len().min(down_flags.len());
        let mut remotes = Vec::with_capacity(count);
        let mut policies = BTreeMap::new();
        let mut advice = RoutingAdvice::default();

        for idx in 0..count {
            let peer_id = format!("peer-{idx}");
            remotes.push(RemoteEntry {
                peer_id: peer_id.clone(),
                priority: priorities[idx],
            });
            let class = if idx % 2 == 0 {
                PeerClass::FullyTrusted
            } else {
                PeerClass::AcceptSignedFrom
            };
            policies.insert(peer_id.clone(), make_policy(&peer_id, class, None, None));
            if down_flags[idx] {
                advice.down.insert(peer_id);
            }
        }

        let disabled = BTreeSet::new();
        let req_id = RequestId([9u8; 32]);
        let base_plan = plan(req_id, &remotes, &policies, &disabled, None, 500);
        let advised_plan = plan(req_id, &remotes, &policies, &disabled, Some(&advice), 500);

        // Advice never removes or adds remotes.
        let base_set: BTreeSet<&String> = base_plan.order.iter().collect();
        let advised_set: BTreeSet<&String> = advised_plan.order.iter().collect();
        prop_assert_eq!(base_set, advised_set);
        prop_assert!(base_plan.skipped.is_empty());
        prop_assert!(advised_plan.skipped.is_empty());

        // Map peer -> (priority, original_position).
        let meta: BTreeMap<String, (u32, usize)> = remotes
            .iter()
            .enumerate()
            .map(|(pos, e)| (e.peer_id.clone(), (e.priority, pos)))
            .collect();

        // Without advice: strictly non-decreasing in `(priority, position)`.
        for pair in base_plan.order.windows(2) {
            let a = meta.get(&pair[0]);
            let b = meta.get(&pair[1]);
            prop_assert!(a < b);
        }

        // With advice: strictly non-decreasing in `(is_down, priority, position)`.
        for pair in advised_plan.order.windows(2) {
            let a = meta
                .get(&pair[0])
                .map(|&(p, pos)| (advice.down.contains(&pair[0]), p, pos));
            let b = meta
                .get(&pair[1])
                .map(|&(p, pos)| (advice.down.contains(&pair[1]), p, pos));
            prop_assert!(a < b);
        }
    }

    #[test]
    fn prop_search_requires_local_first_and_rejects_duplicate_local(
        deadline in 10u64..1_000u64,
        now in 0u64..1_000u64,
    ) {
        let p = Plan {
            request_id: RequestId([2u8; 32]),
            order: vec!["peer-0".to_owned()],
            skipped: Vec::new(),
        };
        let mut search = Search::new(p, 5, true, deadline);

        prop_assert_eq!(search.next(now), Err(SearchError::LocalNotFirst));
        prop_assert_eq!(
            search.record_remote("peer-0", Answer::NotFound),
            Err(SearchError::NotAsked)
        );
        prop_assert_eq!(search.record_local(Answer::NotFound), Ok(()));
        prop_assert_eq!(
            search.record_local(Answer::NotFound),
            Err(SearchError::LocalAlreadyAnswered)
        );
        prop_assert_eq!(
            search.record_remote("wrong-peer", Answer::NotFound),
            Err(SearchError::NotAsked)
        );
    }

    #[test]
    fn prop_search_deduplicates_results_across_local_and_remotes(
        local_bytes in prop::collection::btree_set(0u8..6u8, 0..=3),
        r0_bytes in prop::collection::btree_set(0u8..6u8, 0..=3),
        r1_bytes in prop::collection::btree_set(0u8..6u8, 0..=3),
        limit in 1usize..=6usize,
        stop_at_limit in any::<bool>(),
    ) {
        let p = Plan {
            request_id: RequestId([3u8; 32]),
            order: vec!["peer-0".to_owned(), "peer-1".to_owned()],
            skipped: Vec::new(),
        };
        let mut search = Search::new(p, limit, stop_at_limit, 100);

        let local_ids: BTreeSet<ResultId> = local_bytes.iter().copied().map(result_id).collect();
        let r0_ids: BTreeSet<ResultId> = r0_bytes.iter().copied().map(result_id).collect();
        let r1_ids: BTreeSet<ResultId> = r1_bytes.iter().copied().map(result_id).collect();

        prop_assert_eq!(search.record_local(Answer::Found(local_ids.clone())), Ok(()));

        let mut expected: BTreeMap<ResultId, BTreeSet<Source>> = BTreeMap::new();
        for id in &local_ids {
            expected.entry(*id).or_default().insert(Source::Local);
        }

        let remote_answers = [("peer-0", r0_ids), ("peer-1", r1_ids)];
        let mut step_idx = 0usize;
        loop {
            match search.next(10) {
                Ok(Next::Ask(peer)) => {
                    prop_assert_eq!(peer.as_str(), remote_answers[step_idx].0);
                    let ids = &remote_answers[step_idx].1;
                    for id in ids {
                        expected
                            .entry(*id)
                            .or_default()
                            .insert(Source::Remote(peer.clone()));
                    }
                    prop_assert_eq!(
                        search.record_remote(&peer, Answer::Found(ids.clone())),
                        Ok(())
                    );
                    step_idx += 1;
                }
                Ok(Next::Stop(reason)) => {
                    if stop_at_limit && expected.len() >= limit {
                        prop_assert_eq!(reason, StopReason::LimitReached);
                    } else {
                        prop_assert_eq!(reason, StopReason::Exhausted);
                        prop_assert_eq!(step_idx, 2);
                    }
                    break;
                }
                Err(err) => {
                    return Err(TestCaseError::fail(format!("unexpected search err: {err:?}")));
                }
            }
        }

        let outcome = search.outcome();
        prop_assert_eq!(&outcome.results, &expected);
        prop_assert_eq!(outcome.result_count(), search.result_count());
        prop_assert!(outcome.is_stopped());
        prop_assert_eq!(outcome.not_asked.len(), search.remaining_remotes());
    }

    #[test]
    fn prop_search_not_found_and_failed_partition_without_global_absence(
        outcomes_bool in prop::collection::vec(any::<bool>(), 0..=8),
    ) {
        let order: Vec<String> = (0..outcomes_bool.len())
            .map(|i| format!("peer-{i}"))
            .collect();
        let p = Plan {
            request_id: RequestId([4u8; 32]),
            order: order.clone(),
            skipped: Vec::new(),
        };
        let mut search = Search::new(p, 5, true, 100);
        prop_assert_eq!(search.record_local(Answer::NotFound), Ok(()));

        let mut expected_absent = Vec::new();
        let mut expected_failed = Vec::new();
        for (idx, &is_not_found) in outcomes_bool.iter().enumerate() {
            let expected_peer = format!("peer-{idx}");
            prop_assert_eq!(search.next(10), Ok(Next::Ask(expected_peer.clone())));
            if is_not_found {
                prop_assert_eq!(
                    search.record_remote(&expected_peer, Answer::NotFound),
                    Ok(())
                );
                expected_absent.push(expected_peer);
            } else {
                prop_assert_eq!(
                    search.record_remote(&expected_peer, Answer::Failed),
                    Ok(())
                );
                expected_failed.push(expected_peer);
            }
        }

        prop_assert_eq!(search.next(10), Ok(Next::Stop(StopReason::Exhausted)));
        let outcome = search.outcome();
        prop_assert!(outcome.local_not_found);
        prop_assert_eq!(&outcome.absent_at, &expected_absent);
        prop_assert_eq!(&outcome.failed_at, &expected_failed);
        prop_assert!(outcome.not_asked.is_empty());
        prop_assert_eq!(&outcome.pending, &None);
        prop_assert_eq!(outcome.has_gaps(), !outcome.failed_at.is_empty());
    }

    #[test]
    fn prop_search_deadline_fails_in_flight_peer_and_locks_stop_reason(
        peer_count in 1usize..=6usize,
        deadline in 50u64..500u64,
        overtime in 0u64..200u64,
    ) {
        let order: Vec<String> = (0..peer_count).map(|i| format!("peer-{i}")).collect();
        let p = Plan {
            request_id: RequestId([5u8; 32]),
            order,
            skipped: Vec::new(),
        };
        let mut search = Search::new(p, 10, true, deadline);
        prop_assert_eq!(search.record_local(Answer::NotFound), Ok(()));

        // Dispatch peer-0 before deadline.
        prop_assert_eq!(search.next(deadline - 1), Ok(Next::Ask("peer-0".to_owned())));
        prop_assert_eq!(search.outcome().pending, Some("peer-0".to_owned()));

        // Passing deadline while peer-0 is pending marks peer-0 as failed and stops with Deadline.
        prop_assert_eq!(
            search.next(deadline + overtime),
            Ok(Next::Stop(StopReason::Deadline))
        );
        // Subsequent calls remain idempotently stopped even if clock moves back.
        prop_assert_eq!(
            search.next(0),
            Ok(Next::Stop(StopReason::Deadline))
        );

        let outcome = search.outcome();
        prop_assert_eq!(&outcome.failed_at, &vec!["peer-0".to_owned()]);
        prop_assert_eq!(&outcome.pending, &None);
        prop_assert_eq!(outcome.not_asked.len(), peer_count - 1);
        prop_assert_eq!(search.remaining_remotes(), peer_count - 1);
        prop_assert!(outcome.has_gaps());
    }

    #[test]
    fn prop_search_repeat_next_while_pending_reasks_same_peer(
        repeats in 1usize..=5usize,
    ) {
        let p = Plan {
            request_id: RequestId([6u8; 32]),
            order: vec!["peer-a".to_owned(), "peer-b".to_owned()],
            skipped: Vec::new(),
        };
        let mut search = Search::new(p, 5, true, 100);
        prop_assert_eq!(search.record_local(Answer::NotFound), Ok(()));

        for step in 0..repeats {
            let now = u64::try_from(step)
                .map_err(|err| TestCaseError::fail(format!("step overflow: {err}")))?;
            prop_assert_eq!(search.next(now), Ok(Next::Ask("peer-a".to_owned())));
            prop_assert_eq!(search.remaining_remotes(), 1);
        }
    }
}

#[test]
fn skip_and_stop_reason_stable_labels_and_empty_plan() {
    assert_eq!(SkipReason::NoPolicy.as_str(), "no_policy");
    assert_eq!(SkipReason::PolicyNotInForce.as_str(), "policy_not_in_force");
    assert_eq!(
        SkipReason::ClassForbidsQuery.as_str(),
        "class_forbids_query"
    );
    assert_eq!(SkipReason::Disabled.as_str(), "disabled");
    assert_eq!(SkipReason::DuplicateEntry.as_str(), "duplicate_entry");

    assert_eq!(StopReason::LimitReached.as_str(), "limit_reached");
    assert_eq!(StopReason::Exhausted.as_str(), "exhausted");
    assert_eq!(StopReason::Deadline.as_str(), "deadline");

    let empty = plan(
        RequestId([0u8; 32]),
        &[],
        &BTreeMap::new(),
        &BTreeSet::new(),
        None,
        0,
    );
    assert!(empty.is_empty());
    assert_eq!(empty.eligible_count(), 0);
    assert_eq!(empty.skipped_count(), 0);

    let mut s = Search::new(empty, 1, true, 10);
    assert!(!s.is_stopped());
    assert_eq!(s.record_local(Answer::NotFound), Ok(()));
    assert_eq!(s.next(5), Ok(Next::Stop(StopReason::Exhausted)));
    assert!(s.is_stopped());
    assert!(s.outcome().is_stopped());
    assert!(!s.outcome().has_gaps());
}

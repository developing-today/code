//! Property-based invariant tests for `id_sync::federation::slices::b15_peer_priority`.
//!
//! Strictly additive suite exercising:
//! - `plan` determinism, conservation (`eligible_count + skipped_count == remotes.len()`),
//!   and exact `SkipReason` precedence (`DuplicateEntry`, `NoPolicy`, `PolicyNotInForce`,
//!   `ClassForbidsQuery`, `Disabled`).
//! - Priority + list-position ordering and `RoutingAdvice` demotion (never adding or
//!   removing eligible peers, preserving relative order inside up/down partitions).
//! - `Search` local-first gate (`LocalNotFirst`, `LocalAlreadyAnswered`), `NotAsked`
//!   enforcement, and idempotent `next` while a remote is pending.
//! - Multi-source `ResultId` deduplication, `stop_at_limit` vs. `Deadline` precedence.
//! - Deadline transition moving a pending peer into `failed_at` and preserving
//!   `not_asked` / `has_gaps` invariants.
//! - Exhaustion accounting across `Found`, `NotFound`, and `Failed` remote answers.
//!
//! Refs #10229, #9144, #9110.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b15_peer_priority::{
    Answer, Next, RemoteEntry, ResultId, RoutingAdvice, Search, SearchError, SkipReason, Source,
    StopReason, plan,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use id_sync::federation::slices::b31_peer_classes::{Operation, PeerClass, PeerPolicy};
use proptest::prelude::*;

fn peer_id(tag: u8) -> String {
    format!("peer-{tag}")
}

fn result_id(tag: u8) -> ResultId {
    let mut id = [0_u8; 32];
    id[0] = tag;
    id[31] = tag.wrapping_mul(29).wrapping_add(3);
    id
}

fn make_policy(
    peer: &str,
    class: PeerClass,
    valid_from: Option<u64>,
    expires_at: Option<u64>,
) -> PeerPolicy {
    let mut operations = BTreeSet::new();
    operations.insert(Operation::AcceptData);
    operations.insert(Operation::SendData);
    PeerPolicy {
        peer_id: peer.to_owned(),
        class,
        operations,
        relay_granted: false,
        scope: "default".to_owned(),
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

fn is_query_allowed(class: PeerClass) -> bool {
    matches!(class, PeerClass::FullyTrusted | PeerClass::AcceptSignedFrom)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn plan_determinism_skip_precedence_and_conservation(
        raw_remotes in prop::collection::vec((0_u8..10_u8, 0_u32..20_u32), 0..=14),
        policy_specs in prop::collection::vec(
            (0_u8..10_u8, arb_peer_class(), prop::option::of(50_u64..150_u64), prop::option::of(50_u64..150_u64)),
            0..=10,
        ),
        disabled_tags in prop::collection::btree_set(0_u8..10_u8, 0..=5),
        now in 0_u64..200_u64,
    ) {
        let remotes: Vec<RemoteEntry> = raw_remotes
            .iter()
            .map(|(tag, prio)| RemoteEntry {
                peer_id: peer_id(*tag),
                priority: *prio,
            })
            .collect();

        let mut policies = BTreeMap::new();
        for (tag, class, valid_from, expires_at) in policy_specs {
            let pid = peer_id(tag);
            policies.insert(pid.clone(), make_policy(&pid, class, valid_from, expires_at));
        }

        let disabled: BTreeSet<String> = disabled_tags.iter().copied().map(peer_id).collect();
        let req_id = RequestId([7_u8; 32]);

        let p1 = plan(req_id, &remotes, &policies, &disabled, None, now);
        let p2 = plan(req_id, &remotes, &policies, &disabled, None, now);
        prop_assert_eq!(&p1, &p2);
        prop_assert_eq!(p1.request_id, req_id);
        prop_assert_eq!(p1.eligible_count() + p1.skipped_count(), remotes.len());
        prop_assert_eq!(p1.is_empty(), p1.eligible_count() == 0);

        // Verify unique peers in order and exact skip reasons in list order.
        let unique_order: BTreeSet<&str> = p1.order.iter().map(String::as_str).collect();
        prop_assert_eq!(unique_order.len(), p1.order.len());

        let mut expected_skipped = Vec::new();
        let mut seen = BTreeSet::new();
        for entry in &remotes {
            let reason = if seen.insert(entry.peer_id.as_str()) {
                match policies.get(&entry.peer_id) {
                    None => Some(SkipReason::NoPolicy),
                    Some(pol) if !pol.in_force_at(now) => Some(SkipReason::PolicyNotInForce),
                    Some(pol) if !is_query_allowed(pol.class) => Some(SkipReason::ClassForbidsQuery),
                    Some(_) if disabled.contains(&entry.peer_id) => Some(SkipReason::Disabled),
                    Some(_) => None,
                }
            } else {
                Some(SkipReason::DuplicateEntry)
            };
            if let Some(r) = reason {
                expected_skipped.push((entry.peer_id.clone(), r));
            }
        }
        prop_assert_eq!(&p1.skipped, &expected_skipped);
    }

    #[test]
    fn plan_orders_by_priority_then_position_and_advice_only_demotes_down(
        tags in prop::collection::btree_set(0_u8..12_u8, 1..=8),
        priorities in prop::collection::vec(0_u32..5_u32, 8),
        down_tags in prop::collection::btree_set(0_u8..16_u8, 0..=6),
    ) {
        let mut remotes = Vec::new();
        let mut policies = BTreeMap::new();
        for (idx, tag) in tags.iter().copied().enumerate() {
            let pid = peer_id(tag);
            let prio = priorities.get(idx).copied().unwrap_or(0);
            remotes.push(RemoteEntry {
                peer_id: pid.clone(),
                priority: prio,
            });
            policies.insert(
                pid.clone(),
                make_policy(&pid, PeerClass::FullyTrusted, None, None),
            );
        }

        let disabled = BTreeSet::new();
        let req_id = RequestId([9_u8; 32]);
        let base_plan = plan(req_id, &remotes, &policies, &disabled, None, 100);

        // Verify base plan is strictly sorted by (priority, position).
        let meta: BTreeMap<&str, (u32, usize)> = remotes
            .iter()
            .enumerate()
            .map(|(pos, e)| (e.peer_id.as_str(), (e.priority, pos)))
            .collect();
        for pair in base_plan.order.windows(2) {
            let left = meta.get(pair[0].as_str());
            let right = meta.get(pair[1].as_str());
            prop_assert!(left < right);
        }

        // Apply RoutingAdvice: eligible set and skipped list must remain identical,
        // and all non-down peers precede all down peers while preserving relative order.
        let advice = RoutingAdvice {
            down: down_tags.iter().copied().map(peer_id).collect(),
        };
        let advised = plan(req_id, &remotes, &policies, &disabled, Some(&advice), 100);
        prop_assert_eq!(&advised.skipped, &base_plan.skipped);

        let base_set: BTreeSet<&str> = base_plan.order.iter().map(String::as_str).collect();
        let adv_set: BTreeSet<&str> = advised.order.iter().map(String::as_str).collect();
        prop_assert_eq!(adv_set, base_set);

        let expected_up: Vec<String> = base_plan
            .order
            .iter()
            .filter(|p| !advice.down.contains(*p))
            .cloned()
            .collect();
        let expected_down: Vec<String> = base_plan
            .order
            .iter()
            .filter(|p| advice.down.contains(*p))
            .cloned()
            .collect();
        let mut expected_order = expected_up;
        expected_order.extend(expected_down);
        prop_assert_eq!(&advised.order, &expected_order);
    }

    #[test]
    fn search_enforces_local_first_single_local_and_only_asked_remote(
        peer_count in 1_usize..=5_usize,
        deadline in 50_u64..500_u64,
    ) {
        let mut remotes = Vec::new();
        let mut policies = BTreeMap::new();
        for i in 0..peer_count {
            let pid = peer_id(i as u8);
            remotes.push(RemoteEntry {
                peer_id: pid.clone(),
                priority: i as u32,
            });
            policies.insert(
                pid.clone(),
                make_policy(&pid, PeerClass::AcceptSignedFrom, None, None),
            );
        }
        let p = plan(RequestId([1_u8; 32]), &remotes, &policies, &BTreeSet::new(), None, 10);
        let mut search = Search::new(p, 5, true, deadline);

        // Before local answer: next() returns LocalNotFirst, record_remote returns NotAsked.
        prop_assert_eq!(search.next(10), Err(SearchError::LocalNotFirst));
        prop_assert_eq!(
            search.record_remote("peer-0", Answer::NotFound),
            Err(SearchError::NotAsked)
        );

        // Local answers once; second local answer fails with LocalAlreadyAnswered.
        prop_assert_eq!(search.record_local(Answer::NotFound), Ok(()));
        prop_assert_eq!(
            search.record_local(Answer::NotFound),
            Err(SearchError::LocalAlreadyAnswered)
        );

        // Asking before deadline returns peer-0 and stays on peer-0 until answered.
        prop_assert_eq!(search.next(10), Ok(Next::Ask("peer-0".to_owned())));
        let rem_after_ask = search.remaining_remotes();
        prop_assert_eq!(rem_after_ask, peer_count - 1);
        prop_assert_eq!(search.next(11), Ok(Next::Ask("peer-0".to_owned())));
        prop_assert_eq!(search.remaining_remotes(), rem_after_ask);

        // Wrong peer answer is rejected with NotAsked.
        prop_assert_eq!(
            search.record_remote("peer-99", Answer::NotFound),
            Err(SearchError::NotAsked)
        );
        prop_assert_eq!(search.record_remote("peer-0", Answer::NotFound), Ok(()));
        // Answering the same peer twice is rejected.
        prop_assert_eq!(
            search.record_remote("peer-0", Answer::NotFound),
            Err(SearchError::NotAsked)
        );
    }

    #[test]
    fn search_deduplicates_results_and_respects_stop_at_limit_precedence(
        local_tags in prop::collection::btree_set(0_u8..6_u8, 0..=3),
        remote_a_tags in prop::collection::btree_set(0_u8..8_u8, 0..=4),
        remote_b_tags in prop::collection::btree_set(0_u8..8_u8, 0..=4),
        limit in 1_usize..=5_usize,
        stop_at_limit in any::<bool>(),
    ) {
        let remotes = vec![
            RemoteEntry { peer_id: "peer-a".to_owned(), priority: 1 },
            RemoteEntry { peer_id: "peer-b".to_owned(), priority: 2 },
        ];
        let mut policies = BTreeMap::new();
        policies.insert("peer-a".to_owned(), make_policy("peer-a", PeerClass::FullyTrusted, None, None));
        policies.insert("peer-b".to_owned(), make_policy("peer-b", PeerClass::FullyTrusted, None, None));
        let p = plan(RequestId([2_u8; 32]), &remotes, &policies, &BTreeSet::new(), None, 10);

        let local_ids: BTreeSet<ResultId> = local_tags.iter().copied().map(result_id).collect();
        let a_ids: BTreeSet<ResultId> = remote_a_tags.iter().copied().map(result_id).collect();
        let b_ids: BTreeSet<ResultId> = remote_b_tags.iter().copied().map(result_id).collect();

        let deadline = 100_u64;
        let mut search = Search::new(p, limit, stop_at_limit, deadline);
        prop_assert_eq!(search.record_local(Answer::Found(local_ids.clone())), Ok(()));

        if stop_at_limit && local_ids.len() >= limit {
            // LimitReached takes precedence even if now >= deadline.
            prop_assert_eq!(search.next(deadline + 50), Ok(Next::Stop(StopReason::LimitReached)));
            prop_assert!(search.is_stopped());
            let out = search.outcome();
            prop_assert_eq!(out.result_count(), local_ids.len());
            prop_assert_eq!(&out.not_asked, &vec!["peer-a".to_owned(), "peer-b".to_owned()]); // by-ref: Outcome.not_asked Vec (b15_peer_priority.rs:265), has_gaps(&self) :285
            prop_assert!(out.has_gaps());
        } else {
            prop_assert_eq!(search.next(10), Ok(Next::Ask("peer-a".to_owned())));
            prop_assert_eq!(search.record_remote("peer-a", Answer::Found(a_ids.clone())), Ok(()));

            let mut union_ab: BTreeSet<ResultId> = local_ids.union(&a_ids).copied().collect();
            if stop_at_limit && union_ab.len() >= limit {
                prop_assert_eq!(search.next(20), Ok(Next::Stop(StopReason::LimitReached)));
                let out = search.outcome();
                prop_assert_eq!(out.result_count(), union_ab.len());
                prop_assert_eq!(&out.not_asked, &vec!["peer-b".to_owned()]);
            } else {
                prop_assert_eq!(search.next(20), Ok(Next::Ask("peer-b".to_owned())));
                prop_assert_eq!(search.record_remote("peer-b", Answer::Found(b_ids.clone())), Ok(()));
                union_ab.extend(&b_ids);

                let expected_stop = if stop_at_limit && union_ab.len() >= limit {
                    StopReason::LimitReached
                } else {
                    StopReason::Exhausted
                };
                prop_assert_eq!(search.next(30), Ok(Next::Stop(expected_stop)));
                let out = search.outcome();
                prop_assert_eq!(out.result_count(), union_ab.len());
                for id in &local_ids {
                    let Some(srcs) = out.results.get(id) else {
                        return Err(TestCaseError::fail("local id missing from outcome"));
                    };
                    prop_assert!(srcs.contains(&Source::Local));
                }
                for id in &a_ids {
                    let Some(srcs) = out.results.get(id) else {
                        return Err(TestCaseError::fail("peer-a id missing from outcome"));
                    };
                    prop_assert!(srcs.contains(&Source::Remote("peer-a".to_owned())));
                }
                for id in &b_ids {
                    let Some(srcs) = out.results.get(id) else {
                        return Err(TestCaseError::fail("peer-b id missing from outcome"));
                    };
                    prop_assert!(srcs.contains(&Source::Remote("peer-b".to_owned())));
                }
            }
        }
    }

    #[test]
    fn search_deadline_moves_pending_peer_to_failed_and_preserves_not_asked(
        peer_count in 2_usize..=6_usize,
        deadline in 50_u64..500_u64,
        overrun in 0_u64..100_u64,
    ) {
        let mut remotes = Vec::new();
        let mut policies = BTreeMap::new();
        for i in 0..peer_count {
            let pid = peer_id(i as u8);
            remotes.push(RemoteEntry { peer_id: pid.clone(), priority: i as u32 });
            policies.insert(pid.clone(), make_policy(&pid, PeerClass::FullyTrusted, None, None));
        }
        let p = plan(RequestId([3_u8; 32]), &remotes, &policies, &BTreeSet::new(), None, 10);
        let mut search = Search::new(p, 10, true, deadline);
        prop_assert_eq!(search.record_local(Answer::NotFound), Ok(()));

        // Dispatch peer-0 before deadline, then let deadline expire while peer-0 is pending.
        prop_assert_eq!(search.next(deadline - 1), Ok(Next::Ask("peer-0".to_owned())));
        prop_assert_eq!(search.next(deadline + overrun), Ok(Next::Stop(StopReason::Deadline)));
        // Terminal stop reason is sticky.
        prop_assert_eq!(search.next(0), Ok(Next::Stop(StopReason::Deadline)));

        let out = search.outcome();
        prop_assert!(out.is_stopped());
        prop_assert_eq!(out.stopped, Some(StopReason::Deadline));
        prop_assert!(out.local_not_found);
        prop_assert_eq!(&out.pending, &None); // by-ref: Outcome.pending Option (b15_peer_priority.rs:263)
        prop_assert_eq!(&out.failed_at, &vec!["peer-0".to_owned()]); // by-ref: Outcome.failed_at Vec (b15_peer_priority.rs:261)
        prop_assert_eq!(out.not_asked.len(), peer_count - 1);
        prop_assert!(out.has_gaps());
    }

    #[test]
    fn search_exhaustion_partitions_found_absent_and_failed_peers(
        answer_kinds in prop::collection::vec(0_u8..3_u8, 1..=6),
        local_not_found in any::<bool>(),
    ) {
        let mut remotes = Vec::new();
        let mut policies = BTreeMap::new();
        for i in 0..answer_kinds.len() {
            let pid = peer_id(i as u8);
            remotes.push(RemoteEntry { peer_id: pid.clone(), priority: i as u32 });
            policies.insert(pid.clone(), make_policy(&pid, PeerClass::FullyTrusted, None, None));
        }
        let p = plan(RequestId([4_u8; 32]), &remotes, &policies, &BTreeSet::new(), None, 10);
        let mut search = Search::new(p, 100, false, 1_000);

        let local_ans = if local_not_found {
            Answer::NotFound
        } else {
            Answer::Failed
        };
        prop_assert_eq!(search.record_local(local_ans), Ok(()));

        let mut expected_absent = Vec::new();
        let mut expected_failed = Vec::new();
        let mut expected_found_ids = BTreeSet::new();

        for (idx, kind) in answer_kinds.iter().copied().enumerate() {
            let pid = peer_id(idx as u8);
            prop_assert_eq!(search.next(10 + idx as u64), Ok(Next::Ask(pid.clone())));
            let ans = match kind {
                0 => {
                    let rid = result_id(idx as u8);
                    expected_found_ids.insert(rid);
                    Answer::Found(BTreeSet::from([rid]))
                }
                1 => {
                    expected_absent.push(pid.clone());
                    Answer::NotFound
                }
                _ => {
                    expected_failed.push(pid.clone());
                    Answer::Failed
                }
            };
            prop_assert_eq!(search.record_remote(&pid, ans), Ok(()));
        }

        prop_assert_eq!(search.next(500), Ok(Next::Stop(StopReason::Exhausted)));
        prop_assert_eq!(search.remaining_remotes(), 0);

        let out = search.outcome();
        prop_assert_eq!(out.stopped, Some(StopReason::Exhausted));
        prop_assert_eq!(out.local_not_found, local_not_found);
        prop_assert_eq!(&out.absent_at, &expected_absent);
        prop_assert_eq!(&out.failed_at, &expected_failed);
        prop_assert!(out.not_asked.is_empty());
        prop_assert_eq!(&out.pending, &None); // by-ref: Outcome.pending Option (b15_peer_priority.rs:263)
        prop_assert_eq!(out.result_count(), expected_found_ids.len());
        prop_assert_eq!(out.has_gaps(), !expected_failed.is_empty());
    }
}

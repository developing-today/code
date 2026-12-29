#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based tests for `id_sync::federation::slices::b15_peer_priority` (Run 112).
//!
//! Covers `plan` deterministic priority+position ordering, duplicate/policy/class/disabled
//! `SkipReason` filtering, opt-in `RoutingAdvice` reordering without changing eligibility,
//! and `Search` local-first enforcement, result deduplication across sources, stop reasons
//! (`LimitReached`, `Deadline`, `Exhausted`), and exact per-peer gap accounting.

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b15_peer_priority::{
    Answer, Next, RemoteEntry, RoutingAdvice, Search, SearchError, SkipReason, Source, StopReason,
    plan,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use id_sync::federation::slices::b31_peer_classes::{PeerClass, PeerPolicy};
use proptest::prelude::*;

fn arb_peer_class() -> impl Strategy<Value = PeerClass> {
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

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn plan_enforces_priority_order_skip_reasons_dedup_and_routing_advice_invariance(
        spec in prop::collection::vec((0u8..8, 0u32..5, arb_peer_class(), any::<bool>(), any::<bool>(), any::<bool>(), any::<bool>()), 0..16),
        now in 50u64..150,
    ) {
        let mut remotes = Vec::with_capacity(spec.len());
        let mut policies = BTreeMap::new();
        let mut disabled = BTreeSet::new();
        let mut down = BTreeSet::new();

        for (tag, priority, class, has_policy, in_force, is_disabled, is_down) in spec {
            let peer_id = format!("peer-{tag}");
            remotes.push(RemoteEntry {
                peer_id: peer_id.clone(),
                priority,
            });
            // Configure policy/disabled/down deterministically on first sight of peer_id.
            if !policies.contains_key(&peer_id) && has_policy {
                let (vf, exp) = if in_force {
                    (Some(0), Some(now + 100))
                } else {
                    (Some(0), Some(now))
                };
                policies.insert(peer_id.clone(), make_policy(&peer_id, class, vf, exp));
            }
            if is_disabled {
                disabled.insert(peer_id.clone());
            }
            if is_down {
                down.insert(peer_id);
            }
        }

        let req_id = RequestId([0x42u8; 32]);
        let plain = plan(req_id, &remotes, &policies, &disabled, None, now);
        let advice = RoutingAdvice { down: down.clone() };
        let advised = plan(req_id, &remotes, &policies, &disabled, Some(&advice), now);

        // Conservation: eligible + skipped == remotes.len()
        prop_assert_eq!(plain.eligible_count() + plain.skipped_count(), remotes.len());
        prop_assert_eq!(advised.eligible_count() + advised.skipped_count(), remotes.len());
        prop_assert_eq!(plain.is_empty(), plain.order.is_empty());

        // Advice never changes eligibility or skipped entries.
        prop_assert_eq!(&plain.skipped, &advised.skipped);
        let plain_set: BTreeSet<&String> = plain.order.iter().collect();
        let advised_set: BTreeSet<&String> = advised.order.iter().collect();
        prop_assert_eq!(plain_set.len(), plain.order.len());
        prop_assert_eq!(plain_set, advised_set);

        // Map each peer_id to its first (priority, position) in remotes.
        let mut first_meta: BTreeMap<String, (u32, usize)> = BTreeMap::new();
        for (pos, entry) in remotes.iter().enumerate() {
            first_meta.entry(entry.peer_id.clone()).or_insert((entry.priority, pos));
        }

        // Plain plan is sorted strictly by (priority, first_position).
        for win in plain.order.windows(2) {
            let k0 = first_meta[&win[0]];
            let k1 = first_meta[&win[1]];
            prop_assert!(k0 < k1);
        }

        // Advised plan places non-down peers before down peers, preserving (priority, first_position) within each group.
        for win in advised.order.windows(2) {
            let (p0, pos0) = first_meta[&win[0]];
            let (p1, pos1) = first_meta[&win[1]];
            let k0 = (down.contains(&win[0]), p0, pos0);
            let k1 = (down.contains(&win[1]), p1, pos1);
            prop_assert!(k0 < k1);
        }

        // Every eligible peer has an in-force query-allowed policy and is not disabled.
        for peer in &plain.order {
            let pol = policies.get(peer).unwrap();
            prop_assert!(pol.in_force_at(now));
            prop_assert!(matches!(pol.class, PeerClass::FullyTrusted | PeerClass::AcceptSignedFrom));
            prop_assert!(!disabled.contains(peer));
        }

        // Duplicate entries are skipped with SkipReason::DuplicateEntry.
        let mut seen = BTreeSet::new();
        for entry in &remotes {
            if !seen.insert(entry.peer_id.as_str()) {
                prop_assert!(plain.skipped.iter().any(|(p, r)| p == &entry.peer_id && *r == SkipReason::DuplicateEntry));
            }
        }
    }

    #[test]
    fn search_enforces_local_first_dedup_limit_deadline_and_complete_peer_accounting(
        peer_count in 0usize..7,
        limit in 1usize..6,
        stop_at_limit in any::<bool>(),
        deadline in 5u64..20,
        local_results in prop::collection::btree_set(0u8..8, 0..3),
        remote_steps in prop::collection::vec((0u8..3, prop::collection::btree_set(0u8..8, 1..4), 1u64..6), 0..10),
    ) {
        let mut remotes = Vec::with_capacity(peer_count);
        let mut policies = BTreeMap::new();
        for i in 0..peer_count {
            let pid = format!("p-{i}");
            remotes.push(RemoteEntry {
                peer_id: pid.clone(),
                priority: u32::try_from(i).unwrap_or(0),
            });
            policies.insert(
                pid.clone(),
                make_policy(&pid, PeerClass::FullyTrusted, Some(0), Some(1000)),
            );
        }
        let p = plan(RequestId([1u8; 32]), &remotes, &policies, &BTreeSet::new(), None, 10);
        let expected_order = p.order.clone();

        let mut search = Search::new(p, limit, stop_at_limit, deadline);
        // Consulting remotes before local fails closed.
        prop_assert_eq!(search.next(0), Err(SearchError::LocalNotFirst));
        prop_assert_eq!(search.record_remote("p-0", Answer::NotFound), Err(SearchError::NotAsked));

        let local_ans = if local_results.is_empty() {
            Answer::NotFound
        } else {
            Answer::Found(local_results.iter().map(|&b| [b; 32]).collect())
        };
        prop_assert_eq!(search.record_local(local_ans), Ok(()));
        prop_assert_eq!(search.record_local(Answer::NotFound), Err(SearchError::LocalAlreadyAnswered));

        let mut now = 0u64;
        let mut step_idx = 0usize;
        let mut answered_found: Vec<String> = Vec::new();
        let stop_reason = loop {
            match search.next(now).unwrap() {
                Next::Stop(reason) => break reason,
                Next::Ask(peer) => {
                    // Unasked peer cannot answer.
                    prop_assert_eq!(
                        search.record_remote("unasked-peer", Answer::NotFound),
                        Err(SearchError::NotAsked)
                    );
                    if let Some((kind, ids, dt)) = remote_steps.get(step_idx) {
                        step_idx += 1;
                        now = now.saturating_add(*dt);
                        if now >= deadline {
                            // Next call hits deadline while `peer` is still pending -> moves to failed_at.
                            let terminal = search.next(now).unwrap();
                            prop_assert_eq!(terminal, Next::Stop(StopReason::Deadline));
                            break StopReason::Deadline;
                        }
                        let ans = match kind {
                            0 => {
                                answered_found.push(peer.clone());
                                Answer::Found(ids.iter().map(|&b| [b; 32]).collect())
                            }
                            1 => Answer::NotFound,
                            _ => Answer::Failed,
                        };
                        prop_assert_eq!(search.record_remote(&peer, ans), Ok(()));
                    } else {
                        prop_assert_eq!(search.record_remote(&peer, Answer::NotFound), Ok(()));
                    }
                }
            }
        };

        prop_assert!(search.is_stopped());
        let outcome = search.outcome();
        prop_assert_eq!(outcome.stopped, Some(stop_reason));
        prop_assert!(outcome.is_stopped());
        prop_assert_eq!(outcome.pending.as_ref(), None);
        prop_assert_eq!(outcome.local_not_found, local_results.is_empty());
        prop_assert_eq!(outcome.result_count(), search.result_count());

        // Calling next() after stopped is idempotent and returns the same StopReason.
        prop_assert_eq!(search.next(now.saturating_add(100)), Ok(Next::Stop(stop_reason)));

        // Every local result is attributed to Source::Local.
        for &b in &local_results {
            let sources = outcome.results.get(&[b; 32]).unwrap();
            prop_assert!(sources.contains(&Source::Local));
        }

        // Exact partition: every eligible peer in plan.order appears once across found/absent/failed/not_asked.
        let mut accounted = Vec::new();
        accounted.extend(answered_found);
        accounted.extend(outcome.absent_at.clone());
        accounted.extend(outcome.failed_at.clone());
        accounted.extend(outcome.not_asked.clone());
        accounted.sort();
        let mut expected_sorted = expected_order;
        expected_sorted.sort();
        prop_assert_eq!(accounted, expected_sorted);

        if stop_reason == StopReason::Exhausted {
            prop_assert!(outcome.not_asked.is_empty());
            prop_assert_eq!(search.remaining_remotes(), 0);
        }
        if stop_reason == StopReason::LimitReached {
            prop_assert!(stop_at_limit);
            prop_assert!(outcome.result_count() >= limit);
        }
    }
}

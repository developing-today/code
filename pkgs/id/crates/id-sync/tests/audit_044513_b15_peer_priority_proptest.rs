#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based audit tests for [`id_sync::federation::slices::b15_peer_priority`] (Run 120).
//!
//! Covers `plan` deterministic priority/position ordering, policy/class/disabled/duplicate
//! filtering, advisory `RoutingAdvice` demotion without membership changes, and `Search`
//! local-first enforcement, result deduplication across sources, `stop_at_limit`, per-peer
//! `absent_at`/`failed_at`/`not_asked` partitioning, and deadline handling.
//!
//! Refs #10229, #9110.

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

fn make_policy(peer_id: &str, class: PeerClass, in_force: bool, now: u64) -> PeerPolicy {
    PeerPolicy {
        peer_id: peer_id.to_owned(),
        class,
        operations: BTreeSet::new(),
        relay_granted: false,
        scope: "default".to_owned(),
        policy_version: 1,
        valid_from: Some(0),
        expires_at: if in_force {
            Some(now.saturating_add(100))
        } else {
            Some(now)
        },
    }
}

proptest! {
    #[test]
    fn plan_ordering_filtering_and_routing_advice_invariants(
        req_bytes in any::<[u8; 32]>(),
        now in 10u64..10_000,
        entries in prop::collection::vec((0u8..8, 0u32..5), 0..24),
        classes in prop::collection::vec((arb_peer_class(), any::<bool>(), any::<bool>(), any::<bool>(), any::<bool>()), 8..=8),
    ) {
        let remotes: Vec<RemoteEntry> = entries
            .iter()
            .map(|&(idx, priority)| RemoteEntry {
                peer_id: format!("peer-{idx}"),
                priority,
            })
            .collect();

        let mut policies = BTreeMap::new();
        let mut disabled = BTreeSet::new();
        let mut advice = RoutingAdvice::default();

        for (idx, &(class, has_policy, in_force, is_disabled, is_down)) in classes.iter().enumerate() {
            let pid = format!("peer-{idx}");
            if has_policy {
                policies.insert(pid.clone(), make_policy(&pid, class, in_force, now));
            }
            if is_disabled {
                disabled.insert(pid.clone());
            }
            if is_down {
                advice.down.insert(pid);
            }
        }

        let base_plan = plan(RequestId(req_bytes), &remotes, &policies, &disabled, None, now);
        let advised_plan = plan(
            RequestId(req_bytes),
            &remotes,
            &policies,
            &disabled,
            Some(&advice),
            now,
        );

        // Conservation: every configured remote is either eligible or skipped.
        prop_assert_eq!(base_plan.eligible_count() + base_plan.skipped_count(), remotes.len());
        prop_assert_eq!(advised_plan.eligible_count(), base_plan.eligible_count());
        prop_assert_eq!(advised_plan.skipped, base_plan.skipped.clone());

        // Advice never adds or removes eligible remotes — only reorders down peers after up peers.
        let base_set: BTreeSet<&String> = base_plan.order.iter().collect();
        let advised_set: BTreeSet<&String> = advised_plan.order.iter().collect();
        prop_assert_eq!(base_set.len(), base_plan.order.len());
        prop_assert_eq!(base_set, advised_set);

        // Verify exact ascending (down, priority, first_position) order in advised_plan.
        let mut first_entry: BTreeMap<String, (u32, usize)> = BTreeMap::new();
        for (pos, e) in remotes.iter().enumerate() {
            first_entry.entry(e.peer_id.clone()).or_insert((e.priority, pos));
        }
        for pair in advised_plan.order.windows(2) {
            let (p0, pos0) = first_entry[&pair[0]];
            let (p1, pos1) = first_entry[&pair[1]];
            let key0 = (advice.down.contains(&pair[0]), p0, pos0);
            let key1 = (advice.down.contains(&pair[1]), p1, pos1);
            prop_assert!(key0 < key1);
        }

        // Every skipped entry carries the right reason category for duplicates.
        let mut seen = BTreeSet::new();
        let mut skip_iter = base_plan.skipped.iter();
        for e in &remotes {
            let is_first = seen.insert(e.peer_id.as_str());
            if !is_first {
                let (_, reason) = skip_iter.next().unwrap();
                prop_assert_eq!(*reason, SkipReason::DuplicateEntry);
            } else if !base_plan.order.contains(&e.peer_id) {
                let (_, reason) = skip_iter.next().unwrap();
                prop_assert_ne!(*reason, SkipReason::DuplicateEntry);
            }
        }
    }

    #[test]
    fn search_local_first_dedup_limit_and_partition_invariants(
        req_bytes in any::<[u8; 32]>(),
        peer_count in 1usize..8,
        limit in 1usize..6,
        stop_at_limit in any::<bool>(),
        local_ids in prop::collection::btree_set(0u8..12, 0..4),
        remote_outcomes in prop::collection::vec((0u8..3, prop::collection::btree_set(0u8..12, 0..4)), 8..=8),
    ) {
        let now = 10u64;
        let deadline = 1_000u64;
        let remotes: Vec<RemoteEntry> = (0..peer_count)
            .map(|i| RemoteEntry {
                peer_id: format!("p{i}"),
                priority: i as u32,
            })
            .collect();
        let mut policies = BTreeMap::new();
        for r in &remotes {
            policies.insert(
                r.peer_id.clone(),
                make_policy(&r.peer_id, PeerClass::FullyTrusted, true, now),
            );
        }
        let p = plan(
            RequestId(req_bytes),
            &remotes,
            &policies,
            &BTreeSet::new(),
            None,
            now,
        );
        let mut search = Search::new(p, limit, stop_at_limit, deadline);

        // Must record local answer before next().
        prop_assert_eq!(search.next(now), Err(SearchError::LocalNotFirst));

        let local_ans = if local_ids.is_empty() {
            Answer::NotFound
        } else {
            Answer::Found(local_ids.iter().map(|&b| [b; 32]).collect())
        };
        prop_assert_eq!(search.record_local(local_ans.clone()), Ok(()));
        prop_assert_eq!(search.record_local(Answer::NotFound), Err(SearchError::LocalAlreadyAnswered));
        prop_assert_eq!(search.record_remote("p0", Answer::NotFound), Err(SearchError::NotAsked));

        let mut expected_results: BTreeMap<[u8; 32], BTreeSet<Source>> = BTreeMap::new();
        for &b in &local_ids {
            expected_results.entry([b; 32]).or_default().insert(Source::Local);
        }
        let mut answered_found = Vec::new();

        let stop_reason = loop {
            match search.next(now).unwrap() {
                Next::Stop(reason) => break reason,
                Next::Ask(peer) => {
                    // Asking again before answering returns the same peer.
                    prop_assert_eq!(search.next(now), Ok(Next::Ask(peer.clone())));
                    let idx: usize = peer.strip_prefix('p').unwrap().parse().unwrap();
                    let (kind, ref ids) = remote_outcomes[idx];
                    let ans = match kind {
                        0 => {
                            let set: BTreeSet<[u8; 32]> = ids.iter().map(|&b| [b; 32]).collect();
                            for &rid in &set {
                                expected_results
                                    .entry(rid)
                                    .or_default()
                                    .insert(Source::Remote(peer.clone()));
                            }
                            answered_found.push(peer.clone());
                            Answer::Found(set)
                        }
                        1 => Answer::NotFound,
                        _ => Answer::Failed,
                    };
                    prop_assert_eq!(search.record_remote(&peer, ans), Ok(()));
                }
            }
        };

        let out = search.outcome();
        prop_assert_eq!(out.results.clone(), expected_results);
        prop_assert_eq!(out.local_not_found, local_ids.is_empty());
        prop_assert_eq!(out.pending.clone(), None);
        prop_assert_eq!(out.stopped, Some(stop_reason));

        if stop_at_limit && out.result_count() >= limit {
            prop_assert_eq!(stop_reason, StopReason::LimitReached);
        } else {
            prop_assert_eq!(stop_reason, StopReason::Exhausted);
            prop_assert!(out.not_asked.is_empty());
        }

        // Every eligible remote appears in exactly one bucket.
        let total_accounted =
            answered_found.len() + out.absent_at.len() + out.failed_at.len() + out.not_asked.len();
        prop_assert_eq!(total_accounted, peer_count);
    }

    #[test]
    fn search_deadline_marks_pending_peer_failed_and_preserves_not_asked(
        req_bytes in any::<[u8; 32]>(),
        peer_count in 2usize..8,
        deadline in 50u64..1_000,
    ) {
        let remotes: Vec<RemoteEntry> = (0..peer_count)
            .map(|i| RemoteEntry {
                peer_id: format!("p{i}"),
                priority: i as u32,
            })
            .collect();
        let mut policies = BTreeMap::new();
        for r in &remotes {
            policies.insert(
                r.peer_id.clone(),
                make_policy(&r.peer_id, PeerClass::AcceptSignedFrom, true, 10),
            );
        }
        let p = plan(
            RequestId(req_bytes),
            &remotes,
            &policies,
            &BTreeSet::new(),
            None,
            10,
        );
        let mut search = Search::new(p, 10, true, deadline);
        search.record_local(Answer::NotFound).unwrap();

        prop_assert_eq!(search.next(deadline - 1), Ok(Next::Ask("p0".to_owned())));
        prop_assert_eq!(search.next(deadline), Ok(Next::Stop(StopReason::Deadline)));
        prop_assert!(search.is_stopped());

        let out = search.outcome();
        prop_assert_eq!(out.failed_at.clone(), vec!["p0".to_owned()]);
        prop_assert_eq!(out.pending.clone(), None);
        prop_assert_eq!(out.not_asked.len(), peer_count - 1);
        prop_assert!(out.has_gaps());
    }
}

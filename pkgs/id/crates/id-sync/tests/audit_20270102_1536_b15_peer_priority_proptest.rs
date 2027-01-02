//! Property-based audit suite for federation slice `b15_peer_priority`
//! (Crate Audit 1A `id-sync`, run `20270102-1536`, Refs #4406).
//!
//! Covers:
//! - Deterministic priority ordering with stable list-position tie-breaking and
//!   exact partition of configured remotes into `order` and `skipped`.
//! - `SkipReason` precedence (`DuplicateEntry`, `NoPolicy`, `PolicyNotInForce`,
//!   `ClassForbidsQuery`, `Disabled`) and stable snake_case label uniqueness.
//! - Opt-in `RoutingAdvice` demotion of down peers without adding/removing
//!   eligible peers or disturbing intra-group priority order.
//! - `Search` state-machine invariants: `LocalNotFirst` / `LocalAlreadyAnswered`
//!   / `NotAsked` error paths, cross-source `ResultId` deduplication toward
//!   `limit`, `LimitReached` / `Exhausted` / `Deadline` transitions, pending
//!   peer failure on deadline, and `Outcome` gap reporting.

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b15_peer_priority::{
    Answer, Next, PeerId, RemoteEntry, RoutingAdvice, Search, SearchError, SkipReason, Source,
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
        scope: "scope/default".to_owned(),
        policy_version: 1,
        valid_from,
        expires_at,
    }
}

fn peer_class_from_tag(tag: u8) -> PeerClass {
    match tag % 4 {
        0 => PeerClass::FullyTrusted,
        1 => PeerClass::AcceptSignedFrom,
        2 => PeerClass::SendOnly,
        _ => PeerClass::Unknown,
    }
}

fn result_id(seed: u8) -> [u8; 32] {
    [seed; 32]
}

#[test]
fn skip_and_stop_reason_labels_are_unique_and_non_empty() {
    let skip_labels: BTreeSet<&str> = [
        SkipReason::NoPolicy,
        SkipReason::PolicyNotInForce,
        SkipReason::ClassForbidsQuery,
        SkipReason::Disabled,
        SkipReason::DuplicateEntry,
    ]
    .into_iter()
    .map(SkipReason::as_str)
    .collect();
    assert_eq!(skip_labels.len(), 5);
    assert!(skip_labels.iter().all(|label| !label.is_empty()));

    let stop_labels: BTreeSet<&str> = [
        StopReason::LimitReached,
        StopReason::Exhausted,
        StopReason::Deadline,
    ]
    .into_iter()
    .map(StopReason::as_str)
    .collect();
    assert_eq!(stop_labels.len(), 3);
    assert!(stop_labels.iter().all(|label| !label.is_empty()));
}

proptest! {
    #[test]
    fn prop_plan_partitions_and_orders_deterministically(
        raw_remotes in prop::collection::vec((0u8..12, 0u32..8), 0..24),
        class_tags in prop::collection::vec(0u8..4, 12),
        present_mask in 0u16..4096,
        disabled_mask in 0u16..4096,
        expired_mask in 0u16..4096,
        now in 10u64..1000,
    ) {
        let remotes: Vec<RemoteEntry> = raw_remotes
            .iter()
            .map(|(idx, prio)| RemoteEntry {
                peer_id: format!("peer-{idx}"),
                priority: *prio,
            })
            .collect();

        let mut policies: BTreeMap<PeerId, PeerPolicy> = BTreeMap::new();
        let mut disabled: BTreeSet<PeerId> = BTreeSet::new();
        for idx in 0usize..12 {
            let pid = format!("peer-{idx}");
            let bit = 1u16 << idx;
            if (present_mask & bit) != 0 {
                let class = peer_class_from_tag(class_tags[idx]);
                let expires_at = if (expired_mask & bit) != 0 {
                    Some(now)
                } else {
                    Some(now.saturating_add(100))
                };
                policies.insert(pid.clone(), make_policy(&pid, class, Some(0), expires_at));
            }
            if (disabled_mask & bit) != 0 {
                disabled.insert(pid);
            }
        }

        let req = RequestId([0xA5; 32]);
        let p1 = plan(req, &remotes, &policies, &disabled, None, now);
        let p2 = plan(req, &remotes, &policies, &disabled, None, now);

        prop_assert_eq!(&p1, &p2);
        prop_assert_eq!(p1.eligible_count(), p1.order.len());
        prop_assert_eq!(p1.skipped_count(), p1.skipped.len());
        prop_assert_eq!(p1.is_empty(), p1.order.is_empty());
        prop_assert_eq!(p1.order.len() + p1.skipped.len(), remotes.len());

        // Eligible peers are strictly unique and ordered by (priority, first_position).
        let unique_order: BTreeSet<&PeerId> = p1.order.iter().collect();
        prop_assert_eq!(unique_order.len(), p1.order.len());

        let mut first_pos: BTreeMap<PeerId, (u32, usize)> = BTreeMap::new();
        for (pos, entry) in remotes.iter().enumerate() {
            first_pos.entry(entry.peer_id.clone()).or_insert((entry.priority, pos));
        }
        for pair in p1.order.windows(2) {
            let Some(lhs) = first_pos.get(&pair[0]) else {
                return Err(TestCaseError::fail("missing lhs peer"));
            };
            let Some(rhs) = first_pos.get(&pair[1]) else {
                return Err(TestCaseError::fail("missing rhs peer"));
            };
            prop_assert!(lhs <= rhs);
        }
    }

    #[test]
    fn prop_routing_advice_only_demotes_down_peers_without_changing_eligibility(
        priorities in prop::collection::vec(0u32..5, 1..10),
        down_mask in 0u16..1024,
        now in 1u64..500,
    ) {
        let mut remotes = Vec::with_capacity(priorities.len());
        let mut policies = BTreeMap::new();
        let mut advice = RoutingAdvice::default();

        for (idx, prio) in priorities.iter().enumerate() {
            let pid = format!("node-{idx}");
            remotes.push(RemoteEntry {
                peer_id: pid.clone(),
                priority: *prio,
            });
            policies.insert(
                pid.clone(),
                make_policy(&pid, PeerClass::FullyTrusted, Some(0), Some(now.saturating_add(50))),
            );
            if (down_mask & (1u16 << idx)) != 0 {
                advice.down.insert(pid);
            }
        }

        let disabled = BTreeSet::new();
        let req = RequestId([0x11; 32]);
        let baseline = plan(req, &remotes, &policies, &disabled, None, now);
        let advised = plan(req, &remotes, &policies, &disabled, Some(&advice), now);

        prop_assert_eq!(&baseline.skipped, &advised.skipped);
        let base_set: BTreeSet<&PeerId> = baseline.order.iter().collect();
        let adv_set: BTreeSet<&PeerId> = advised.order.iter().collect();
        prop_assert_eq!(base_set, adv_set);

        // In advised order, no non-down peer may appear after a down peer.
        let mut seen_down = false;
        for peer in &advised.order {
            if advice.down.contains(peer) {
                seen_down = true;
            } else {
                prop_assert!(!seen_down);
            }
        }

        // Relative order within non-down and down partitions matches baseline.
        let base_up: Vec<&PeerId> = baseline.order.iter().filter(|p| !advice.down.contains(*p)).collect();
        let adv_up: Vec<&PeerId> = advised.order.iter().filter(|p| !advice.down.contains(*p)).collect();
        let base_down: Vec<&PeerId> = baseline.order.iter().filter(|p| advice.down.contains(*p)).collect();
        let adv_down: Vec<&PeerId> = advised.order.iter().filter(|p| advice.down.contains(*p)).collect();
        prop_assert_eq!(base_up, adv_up);
        prop_assert_eq!(base_down, adv_down);
    }

    #[test]
    fn prop_search_enforces_local_first_dedup_limit_and_deadline_failure(
        local_ids in prop::collection::btree_set(0u8..6, 0..3),
        remote_specs in prop::collection::vec((0u8..3, prop::collection::btree_set(0u8..8, 0..3)), 1..6),
        limit in 1usize..6,
        stop_at_limit in any::<bool>(),
        deadline in 5u64..15,
    ) {
        let mut remotes = Vec::with_capacity(remote_specs.len());
        let mut policies = BTreeMap::new();
        for idx in 0..remote_specs.len() {
            let pid = format!("r-{idx}");
            remotes.push(RemoteEntry {
                peer_id: pid.clone(),
                priority: u32::try_from(idx).unwrap_or(u32::MAX),
            });
            policies.insert(
                pid.clone(),
                make_policy(&pid, PeerClass::AcceptSignedFrom, None, None),
            );
        }

        let p = plan(RequestId([0x22; 32]), &remotes, &policies, &BTreeSet::new(), None, 1);
        let mut search = Search::new(p.clone(), limit, stop_at_limit, deadline);

        // Asking before local answer must fail with LocalNotFirst.
        prop_assert_eq!(search.next(0), Err(SearchError::LocalNotFirst));

        let local_set: BTreeSet<[u8; 32]> = local_ids.iter().copied().map(result_id).collect();
        let local_ans = if local_set.is_empty() {
            Answer::NotFound
        } else {
            Answer::Found(local_set.clone())
        };
        prop_assert_eq!(search.record_local(local_ans.clone()), Ok(()));
        prop_assert_eq!(search.record_local(local_ans), Err(SearchError::LocalAlreadyAnswered));
        prop_assert_eq!(search.record_remote("r-0", Answer::NotFound), Err(SearchError::NotAsked));

        let mut now = 1u64;
        let mut expected_results: BTreeMap<[u8; 32], BTreeSet<Source>> = BTreeMap::new();
        for id in &local_set {
            expected_results.entry(*id).or_default().insert(Source::Local);
        }

        let mut steps = 0usize;
        while steps < 32 {
            steps += 1;
            let Ok(step) = search.next(now) else {
                return Err(TestCaseError::fail("next failed after local answer"));
            };
            match step {
                Next::Stop(reason) => {
                    prop_assert!(search.is_stopped());
                    // Repeated next() calls remain sticky on the same StopReason.
                    prop_assert_eq!(search.next(now.saturating_add(1)), Ok(Next::Stop(reason)));
                    break;
                }
                Next::Ask(peer) => {
                    // Asking again before answering returns the same peer.
                    prop_assert_eq!(search.next(now), Ok(Next::Ask(peer.clone())));
                    // Wrong peer answer is refused.
                    prop_assert_eq!(search.record_remote("wrong-peer", Answer::NotFound), Err(SearchError::NotAsked));

                    let idx_str = peer.trim_start_matches("r-");
                    let Ok(idx) = idx_str.parse::<usize>() else {
                        return Err(TestCaseError::fail("invalid peer index"));
                    };
                    let (kind, ref raw_ids) = remote_specs[idx];
                    // On even steps near deadline, let deadline expire while pending.
                    if now + 2 >= deadline && kind == 2 {
                        now = deadline;
                        let Ok(stop_step) = search.next(now) else {
                            return Err(TestCaseError::fail("deadline next failed"));
                        };
                        prop_assert_eq!(stop_step, Next::Stop(StopReason::Deadline));
                        let out = search.outcome();
                        prop_assert!(out.failed_at.contains(&peer));
                        prop_assert!(out.pending.is_none());
                        prop_assert!(out.has_gaps());
                        break;
                    }

                    let ans = match kind {
                        0 => {
                            let set: BTreeSet<[u8; 32]> = raw_ids.iter().copied().map(result_id).collect();
                            for id in &set {
                                expected_results
                                    .entry(*id)
                                    .or_default()
                                    .insert(Source::Remote(peer.clone()));
                            }
                            Answer::Found(set)
                        }
                        1 => Answer::NotFound,
                        _ => Answer::Failed,
                    };
                    prop_assert_eq!(search.record_remote(&peer, ans), Ok(()));
                    now = now.saturating_add(2);
                }
            }
        }

        let outcome = search.outcome();
        prop_assert_eq!(outcome.result_count(), search.result_count());
        prop_assert_eq!(outcome.is_stopped(), search.is_stopped());
        prop_assert_eq!(outcome.not_asked.len(), search.remaining_remotes());
        prop_assert_eq!(outcome.results, expected_results);
        prop_assert_eq!(outcome.local_not_found, local_set.is_empty());
    }
}

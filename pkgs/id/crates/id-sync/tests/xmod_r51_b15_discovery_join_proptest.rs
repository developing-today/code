//! Run 51 cross-module property tests for `federation::slices::b15_peer_priority`
//! and `discovery_join` (Refs #4406).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use id_sync::announcement::{Announcement, Occupancy, Subject, Visibility};
use id_sync::discovery_client::{ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE};
use id_sync::discovery_join::{
    DIRECT_DISCLOSURE, FACTS_ABSENT_DISCLOSURE, FactsState, JoinRoute, facts_state, route_for,
};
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
        Just(PeerClass::SendOnly),
        Just(PeerClass::AcceptSignedFrom),
        Just(PeerClass::Unknown),
    ]
}

fn make_policy(
    peer_id: String,
    class: PeerClass,
    valid_from: Option<u64>,
    expires_at: Option<u64>,
) -> PeerPolicy {
    PeerPolicy {
        peer_id,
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
    fn b15_plan_partitions_and_orders_up_before_down(
        req_bytes in any::<[u8; 32]>(),
        raw_entries in prop::collection::vec((0u8..8u8, 0u32..50u32), 0..=16),
        classes in prop::collection::vec(prop::option::of((arb_peer_class(), any::<bool>())), 8..=8),
        disabled_mask in any::<u8>(),
        down_mask in any::<u8>(),
        now in 100u64..1000u64,
    ) {
        let remotes: Vec<RemoteEntry> = raw_entries
            .into_iter()
            .map(|(idx, priority)| RemoteEntry {
                peer_id: format!("peer-{idx}"),
                priority,
            })
            .collect();

        let mut policies = BTreeMap::new();
        for (idx, maybe_cfg) in classes.into_iter().enumerate() {
            let pid = format!("peer-{idx}");
            if let Some((class, active)) = maybe_cfg {
                let (vf, exp) = if active {
                    (Some(0), Some(now + 100))
                } else {
                    (Some(0), Some(now))
                };
                policies.insert(pid.clone(), make_policy(pid, class, vf, exp));
            }
        }

        let mut disabled = BTreeSet::new();
        let mut advice = RoutingAdvice::default();
        for idx in 0u8..8u8 {
            let pid = format!("peer-{idx}");
            if (disabled_mask & (1u8 << idx)) != 0 {
                disabled.insert(pid.clone());
            }
            if (down_mask & (1u8 << idx)) != 0 {
                advice.down.insert(pid);
            }
        }

        let p = plan(RequestId(req_bytes), &remotes, &policies, &disabled, Some(&advice), now);
        prop_assert_eq!(p.request_id, RequestId(req_bytes));
        prop_assert_eq!(p.order.len() + p.skipped.len(), remotes.len());

        // No duplicates in order, and every ordered peer is eligible.
        let order_set: BTreeSet<&String> = p.order.iter().collect();
        prop_assert_eq!(order_set.len(), p.order.len());
        for pid in &p.order {
            let pol = policies.get(pid).expect("ordered peer has policy");
            prop_assert!(pol.in_force_at(now));
            prop_assert!(matches!(pol.class, PeerClass::FullyTrusted | PeerClass::AcceptSignedFrom));
            prop_assert!(!disabled.contains(pid));
        }

        // First-seen priority map for checking ordering invariant.
        let mut first_prio = BTreeMap::new();
        for entry in &remotes {
            first_prio.entry(entry.peer_id.clone()).or_insert(entry.priority);
        }
        for pair in p.order.windows(2) {
            let a_down = advice.down.contains(&pair[0]);
            let b_down = advice.down.contains(&pair[1]);
            let a_prio = first_prio[&pair[0]];
            let b_prio = first_prio[&pair[1]];
            prop_assert!((a_down, a_prio) <= (b_down, b_prio));
        }

        // Verify duplicate entries are classified as DuplicateEntry.
        let mut seen = BTreeSet::new();
        let mut expected_dups = 0usize;
        for entry in &remotes {
            if !seen.insert(entry.peer_id.as_str()) {
                expected_dups += 1;
            }
        }
        let actual_dups = p
            .skipped
            .iter()
            .filter(|(_, r)| *r == SkipReason::DuplicateEntry)
            .count();
        prop_assert_eq!(actual_dups, expected_dups);
    }

    #[test]
    fn b15_search_local_first_and_exhaustive_stepping(
        req_bytes in any::<[u8; 32]>(),
        peer_count in 0usize..=5usize,
        limit in 1usize..=4usize,
        stop_at_limit in any::<bool>(),
        local_hits in prop::collection::btree_set(any::<[u8; 32]>(), 0..=3),
        remote_modes in prop::collection::vec(0u8..=2u8, 0..=5),
    ) {
        let mut remotes = Vec::new();
        let mut policies = BTreeMap::new();
        for i in 0..peer_count {
            let pid = format!("p{i}");
            remotes.push(RemoteEntry {
                peer_id: pid.clone(),
                priority: u32::try_from(i).expect("small usize"),
            });
            policies.insert(
                pid.clone(),
                make_policy(pid, PeerClass::FullyTrusted, Some(0), Some(1000)),
            );
        }

        let p = plan(
            RequestId(req_bytes),
            &remotes,
            &policies,
            &BTreeSet::new(),
            None,
            100,
        );
        let mut search = Search::new(p, limit, stop_at_limit, 500);

        // Local must be recorded first.
        prop_assert_eq!(search.next(100), Err(SearchError::LocalNotFirst));
        let local_ans = if local_hits.is_empty() {
            Answer::NotFound
        } else {
            Answer::Found(local_hits.clone())
        };
        prop_assert_eq!(search.record_local(local_ans), Ok(()));
        prop_assert_eq!(
            search.record_local(Answer::NotFound),
            Err(SearchError::LocalAlreadyAnswered)
        );
        prop_assert_eq!(
            search.record_remote("unasked-peer", Answer::NotFound),
            Err(SearchError::NotAsked)
        );

        let mut step = 0usize;
        let stop_reason = loop {
            match search.next(100).expect("local already recorded") {
                Next::Stop(reason) => break reason,
                Next::Ask(peer) => {
                    let mode = remote_modes.get(step).copied().unwrap_or(1);
                    let ans = match mode {
                        0 => {
                            let mut set = BTreeSet::new();
                            set.insert([u8::try_from(step).expect("small"); 32]);
                            Answer::Found(set)
                        }
                        1 => Answer::NotFound,
                        _ => Answer::Failed,
                    };
                    prop_assert_eq!(search.record_remote(&peer, ans), Ok(()));
                    step += 1;
                }
            }
        };

        let out = search.outcome();
        prop_assert_eq!(out.stopped, Some(stop_reason));
        prop_assert_eq!(out.local_not_found, local_hits.is_empty());
        prop_assert!(out.pending.is_none());
        if stop_reason == StopReason::Exhausted {
            prop_assert!(out.not_asked.is_empty());
        }
        for id in &local_hits {
            let sources = out.results.get(id).expect("local hit preserved");
            prop_assert!(sources.contains(&Source::Local));
        }
    }

    #[test]
    fn discovery_join_route_and_disclosure_invariants(
        relay_required in any::<bool>(),
        facts_required in any::<bool>(),
        relay_hint in prop::option::of("[a-z0-9.-]{3,24}"),
    ) {
        let cfg = ClientDiscoveryConfig {
            subscribed_registries: vec![],
            relay_required,
            facts_required,
        };
        let relay_url = relay_hint.map(|h| format!("https://{h}"));
        let res = route_for(&cfg, relay_url.as_deref());

        match (relay_required, relay_url) {
            (false, r) => {
                let route = res.expect("direct allowed always succeeds");
                prop_assert_eq!(route.clone(), JoinRoute::DirectAllowed { relay: r });
                prop_assert!(route.opens_direct());
                prop_assert_eq!(route.disclosure(), DIRECT_DISCLOSURE);
            }
            (true, Some(r)) => {
                let route = res.expect("relay-required succeeds when relay present");
                prop_assert_eq!(route.clone(), JoinRoute::RelayOnly { relay: r });
                prop_assert!(!route.opens_direct());
                prop_assert_eq!(route.disclosure(), RELAY_REQUIRED_DISCLOSURE);
            }
            (true, None) => {
                prop_assert!(res.is_err());
            }
        }
    }

    #[test]
    fn discovery_join_facts_state_absent_invariant(
        world_id in any::<[u8; 32]>(),
        facts_hash in prop::option::of(any::<[u8; 32]>()),
        seq in any::<u64>(),
    ) {
        let ann = Announcement {
            world_id,
            name: "test-world".to_owned(),
            description: "desc".to_owned(),
            subject: Subject::Program { content_hash: [0u8; 32] },
            occupancy: Occupancy::HasRoom,
            tags: vec![],
            visibility: Visibility::Listed,
            issued_at: 100,
            expires_at: 200,
            seq,
            facts_hash,
        };
        let state = facts_state(&ann, None);
        prop_assert_eq!(state.clone(), FactsState::Absent);
        prop_assert!(!state.is_verified());
        prop_assert_eq!(state.disclosure(), FACTS_ABSENT_DISCLOSURE);
    }
}

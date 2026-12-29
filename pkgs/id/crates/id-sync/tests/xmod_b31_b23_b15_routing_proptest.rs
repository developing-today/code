//! Cross-module property-based invariants across federation slices
//! B31 (`b31_peer_classes`), B23 (`b23_routing_state`), and B15
//! (`b15_peer_priority`).
//!
//! Refs #10186, #10251, #10229, #9144, #9106, #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[allow(dead_code)]
#[path = "../src/federation/slices/b20_request_identity.rs"]
mod b20_request_identity;

#[allow(dead_code)]
#[path = "../src/federation/slices/b31_peer_classes.rs"]
mod b31_peer_classes;

#[allow(dead_code)]
#[path = "../src/federation/slices/b32_ingest_gate.rs"]
mod b32_ingest_gate;

#[allow(dead_code)]
#[path = "../src/federation/slices/b23_routing_state.rs"]
mod b23_routing_state;

#[allow(dead_code)]
#[path = "../src/federation/slices/b15_peer_priority.rs"]
mod b15_peer_priority;

use std::collections::{BTreeMap, BTreeSet};

use b15_peer_priority::{
    Answer, Next, RemoteEntry, RoutingAdvice, Search, SkipReason, Source, StopReason, plan,
};
use b20_request_identity::RequestId;
use b23_routing_state::{LinkStatus, RouteObservation, RoutingMode, RoutingPolicy, RoutingState};
use b31_peer_classes::{
    Decision, DenyReason, Direction, GateEvidence, Operation, PeerClass, PeerPolicy, decide,
};
use b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, SignerAuthorization, sign_envelope,
};
use ed25519_dalek::SigningKey;
use proptest::prelude::*;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn peer_class_strategy() -> impl Strategy<Value = PeerClass> {
    prop_oneof![
        Just(PeerClass::FullyTrusted),
        Just(PeerClass::SendOnly),
        Just(PeerClass::AcceptSignedFrom),
        Just(PeerClass::Unknown),
    ]
}

fn make_policy(peer_id: &str, class: PeerClass, scope: &str) -> PeerPolicy {
    let mut ops = BTreeSet::new();
    ops.insert(Operation::AcceptData);
    ops.insert(Operation::SendData);
    PeerPolicy {
        peer_id: peer_id.to_owned(),
        class,
        operations: ops,
        relay_granted: false,
        scope: scope.to_owned(),
        policy_version: 1,
        valid_from: Some(10),
        expires_at: Some(10_000),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// Signed B23 route observations feed advisory `RoutingAdvice` into B15
    /// `plan`: unreachable peers are demoted behind reachable peers, while
    /// B31 peer-class gating is never bypassed by routing advice.
    #[test]
    fn b23_observations_advise_b15_without_bypassing_b31_class_gates(
        obs_seed in 1u8..=200u8,
        p0 in 0u32..50u32,
        p1 in 0u32..50u32,
        p2 in 0u32..50u32,
        c0 in peer_class_strategy(),
        c1 in peer_class_strategy(),
        c2 in peer_class_strategy(),
        r0_up in any::<bool>(),
        r1_up in any::<bool>(),
        r2_up in any::<bool>(),
    ) {
        let scope = "scope/route";
        let observer = format!("obs-{obs_seed}");
        let sk = signing_key(obs_seed);
        let vk = sk.verifying_key().to_bytes();

        let mut links = BTreeMap::new();
        links.insert(
            "peer-a".to_owned(),
            if r0_up { LinkStatus::Reachable } else { LinkStatus::Unreachable },
        );
        links.insert(
            "peer-b".to_owned(),
            if r1_up { LinkStatus::Reachable } else { LinkStatus::Unreachable },
        );
        links.insert(
            "peer-c".to_owned(),
            if r2_up { LinkStatus::Reachable } else { LinkStatus::Unreachable },
        );

        let obs = RouteObservation {
            observer: observer.clone(),
            scope: scope.to_owned(),
            observed_at: 100,
            expires_at: 500,
            links,
        };
        let encoded = obs.encode();
        prop_assert_eq!(RouteObservation::decode(&encoded), Some(obs.clone()));

        let mut scopes = BTreeSet::new();
        scopes.insert(scope.to_owned());
        let gate = IngestGate::new(
            vec![SignerAuthorization {
                identity: observer.clone(),
                verifying_key: vk,
                scopes,
            }],
            FreshnessWindow {
                max_age: 100,
                max_future_skew: 10,
            },
        );
        let mut state = RoutingState::new(
            scope.to_owned(),
            gate,
            RoutingPolicy {
                mode: RoutingMode::Dynamic,
                max_ttl: 1_000,
                revalidate_after: 200,
                configured_peers: BTreeSet::new(),
                static_links: BTreeSet::new(),
            },
        );
        let env = sign_envelope(&sk, &observer, scope, &encoded, [obs_seed; 32], 100);
        state.ingest(IngressPath::Remote, &env, 120).expect("valid observation ingested");

        let topo = state.topology(150);
        let reachable = topo.reachable();

        // Derive B15 RoutingAdvice from B23 PartialTopology: any peer not reachable is advisory-down.
        let all_peers = ["peer-a", "peer-b", "peer-c"];
        let mut down = BTreeSet::new();
        for p in all_peers {
            if !reachable.contains(p) {
                down.insert(p.to_owned());
            }
        }
        let advice = RoutingAdvice { down: down.clone() };

        let remotes = vec![
            RemoteEntry { peer_id: "peer-a".to_owned(), priority: p0 },
            RemoteEntry { peer_id: "peer-b".to_owned(), priority: p1 },
            RemoteEntry { peer_id: "peer-c".to_owned(), priority: p2 },
        ];
        let mut policies = BTreeMap::new();
        policies.insert("peer-a".to_owned(), make_policy("peer-a", c0, scope));
        policies.insert("peer-b".to_owned(), make_policy("peer-b", c1, scope));
        policies.insert("peer-c".to_owned(), make_policy("peer-c", c2, scope));

        let p = plan(RequestId([obs_seed; 32]), &remotes, &policies, &BTreeSet::new(), Some(&advice), 150);

        // Invariant 1: B31 gate holds — only FullyTrusted / AcceptSignedFrom appear in order.
        for peer in &p.order {
            let pol = policies.get(peer).expect("policy exists");
            prop_assert!(matches!(
                pol.class,
                PeerClass::FullyTrusted | PeerClass::AcceptSignedFrom
            ));
            // Also verify B31 decide() never bypasses GateEvidence even for FullyTrusted.
            prop_assert_eq!(
                decide(Some(pol), Operation::AcceptData, Direction::Inbound, &GateEvidence::default(), 150),
                Decision::Deny(DenyReason::GateNotPassed)
            );
            prop_assert_eq!(
                decide(Some(pol), Operation::AcceptData, Direction::Inbound, &GateEvidence::all_pass(), 150),
                Decision::Allow
            );
        }

        // Invariant 2: SendOnly / Unknown are always skipped with ClassForbidsQuery.
        for (peer, reason) in &p.skipped {
            let pol = policies.get(peer).expect("policy exists");
            prop_assert!(matches!(pol.class, PeerClass::SendOnly | PeerClass::Unknown));
            prop_assert_eq!(*reason, SkipReason::ClassForbidsQuery);
        }

        // Invariant 3: Advisory-down peers never precede reachable peers in `p.order`.
        let mut seen_down = false;
        for peer in &p.order {
            let is_down = down.contains(peer);
            if seen_down {
                prop_assert!(is_down, "reachable peer {} placed after down peer", peer);
            }
            seen_down |= is_down;
        }
    }

    /// B15 `Search` enforces local-first, stops at limit when `stop_at_limit`
    /// is true, records absent vs. failed peers distinctly, and never loses
    /// deduplicated result provenance.
    #[test]
    fn b15_search_lifecycle_local_first_limit_and_provenance(
        local_hit in any::<bool>(),
        r1_hit in any::<bool>(),
        r2_failed in any::<bool>(),
        stop_at_limit in any::<bool>(),
    ) {
        let scope = "scope/search";
        let remotes = vec![
            RemoteEntry { peer_id: "r1".to_owned(), priority: 1 },
            RemoteEntry { peer_id: "r2".to_owned(), priority: 2 },
        ];
        let mut policies = BTreeMap::new();
        policies.insert("r1".to_owned(), make_policy("r1", PeerClass::FullyTrusted, scope));
        policies.insert("r2".to_owned(), make_policy("r2", PeerClass::AcceptSignedFrom, scope));

        let p = plan(RequestId([9u8; 32]), &remotes, &policies, &BTreeSet::new(), None, 100);
        let mut search = Search::new(p, 1, stop_at_limit, 500);

        // Local-first invariant: asking before local answer fails.
        prop_assert!(search.next(100).is_err());

        let id_local = [1u8; 32];
        let id_r1 = [2u8; 32];
        if local_hit {
            let mut set = BTreeSet::new();
            set.insert(id_local);
            search.record_local(Answer::Found(set)).expect("local found");
        } else {
            search.record_local(Answer::NotFound).expect("local not found");
        }

        let first = search.next(110).expect("first next");
        if local_hit && stop_at_limit {
            prop_assert_eq!(first, Next::Stop(StopReason::LimitReached));
            let out = search.outcome();
            prop_assert_eq!(out.stopped, Some(StopReason::LimitReached));
            prop_assert_eq!(out.not_asked, vec!["r1".to_owned(), "r2".to_owned()]);
            prop_assert!(out.results.get(&id_local).is_some_and(|s| s.contains(&Source::Local)));
        } else {
            prop_assert_eq!(first, Next::Ask("r1".to_owned()));
            if r1_hit {
                let mut set = BTreeSet::new();
                set.insert(id_r1);
                search.record_remote("r1", Answer::Found(set)).expect("r1 found");
            } else {
                search.record_remote("r1", Answer::NotFound).expect("r1 not found");
            }

            let second = search.next(120).expect("second next");
            if (local_hit || r1_hit) && stop_at_limit {
                prop_assert_eq!(second, Next::Stop(StopReason::LimitReached));
            } else {
                prop_assert_eq!(second, Next::Ask("r2".to_owned()));
                if r2_failed {
                    search.record_remote("r2", Answer::Failed).expect("r2 failed");
                } else {
                    search.record_remote("r2", Answer::NotFound).expect("r2 not found");
                }
                let done = search.next(130).expect("exhausted");
                prop_assert_eq!(done, Next::Stop(StopReason::Exhausted));
                let out = search.outcome();
                prop_assert_eq!(out.failed_at.contains(&"r2".to_owned()), r2_failed);
                prop_assert_eq!(out.absent_at.contains(&"r2".to_owned()), !r2_failed);
            }
        }
    }
}

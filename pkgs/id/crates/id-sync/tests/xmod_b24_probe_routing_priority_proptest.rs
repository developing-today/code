//! Cross-module property-based tests spanning `b24_topology_probe`,
//! `b23_routing_state`, `b32_ingest_gate`, `b31_peer_classes`, and
//! `b15_peer_priority`.
//!
//! Verifies that signed B24 topology probe observations round-trip through B23
//! wire encoding, admit cleanly through B32 into `RoutingState`, feed advisory
//! down-sets into B15 `plan`, never bypass B31 peer-class eligibility, and
//! gracefully degrade when probes expire or are disabled.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "../src/federation/slices/b20_request_identity.rs"]
#[allow(dead_code)]
mod b20_request_identity;

#[path = "../src/federation/slices/b31_peer_classes.rs"]
#[allow(dead_code)]
mod b31_peer_classes;

#[path = "../src/federation/slices/b32_ingest_gate.rs"]
#[allow(dead_code)]
mod b32_ingest_gate;

#[path = "../src/federation/slices/b23_routing_state.rs"]
#[allow(dead_code)]
mod b23_routing_state;

#[path = "../src/federation/slices/b24_topology_probe.rs"]
#[allow(dead_code)]
mod b24_topology_probe;

#[path = "../src/federation/slices/b15_peer_priority.rs"]
#[allow(dead_code)]
mod b15_peer_priority;

use std::collections::{BTreeMap, BTreeSet};

use b15_peer_priority::{RemoteEntry, RoutingAdvice, SkipReason, plan};
use b20_request_identity::RequestId;
use b23_routing_state::{
    LinkStatus, RouteObservation, RoutingMode, RoutingPolicy, RoutingState,
};
use b24_topology_probe::{ProbeConfig, Prober, respond};
use b31_peer_classes::{Operation, PeerClass, PeerPolicy};
use b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, SignerAuthorization, sign_envelope,
};
use ed25519_dalek::SigningKey;
use proptest::prelude::*;

const SCOPE: &str = "routing/xmod";
const BASE_NOW: u64 = 10_000;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn peer_policy(peer: &str, class: PeerClass) -> PeerPolicy {
    PeerPolicy {
        peer_id: peer.to_owned(),
        class,
        operations: BTreeSet::from([Operation::QueryRelay]),
        relay_granted: false,
        scope: SCOPE.to_owned(),
        policy_version: 1,
        valid_from: None,
        expires_at: None,
    }
}

proptest! {
    #[test]
    fn b24_probe_feeds_b23_routing_and_b15_priority_without_bypassing_b31(
        nonce_bob in any::<[u8; 32]>(),
        nonce_carol in any::<[u8; 32]>(),
        prio_bob in 1u32..100u32,
        prio_carol in 1u32..100u32,
        bob_responds in any::<bool>(),
        carol_responds in any::<bool>(),
    ) {
        let k_alice = signing_key(1);
        let k_bob = signing_key(2);
        let k_carol = signing_key(3);

        let mut peers = BTreeMap::new();
        peers.insert("bob".to_owned(), k_bob.verifying_key());
        peers.insert("carol".to_owned(), k_carol.verifying_key());

        let cfg = ProbeConfig {
            interval: 60,
            jitter: 10,
            timeout: 20,
            ttl: 120,
        };
        let mut prober = Prober::new(
            "alice".to_owned(),
            k_alice.clone(),
            SCOPE.to_owned(),
            cfg,
            peers,
            BASE_NOW,
        )
        .unwrap();

        let req_bob = prober.start("bob", nonce_bob, BASE_NOW).unwrap();
        let req_carol = prober.start("carol", nonce_carol, BASE_NOW).unwrap();

        if bob_responds {
            let resp = respond(&k_bob, "bob", &req_bob, &k_alice.verifying_key(), BASE_NOW + 5).unwrap();
            prober.receive(&resp, BASE_NOW + 6).unwrap();
        }
        if carol_responds {
            let resp = respond(&k_carol, "carol", &req_carol, &k_alice.verifying_key(), BASE_NOW + 5).unwrap();
            prober.receive(&resp, BASE_NOW + 6).unwrap();
        }

        // Expire any unanswered probes after timeout.
        let expired = prober.expire(BASE_NOW + 25);
        prop_assert_eq!(expired.contains(&"bob".to_owned()), !bob_responds);
        prop_assert_eq!(expired.contains(&"carol".to_owned()), !carol_responds);

        let obs = prober
            .observation(BASE_NOW + 25)
            .expect("prober with evidence must emit RouteObservation");
        let encoded = obs.encode();
        let decoded = RouteObservation::decode(&encoded).expect("canonical observation must decode");
        prop_assert_eq!(decoded, obs.clone());

        // Ingest signed observation into B23 RoutingState via B32 IngestGate.
        let gate = IngestGate::new(
            vec![SignerAuthorization {
                identity: "alice".to_owned(),
                verifying_key: k_alice.verifying_key().to_bytes(),
                scopes: BTreeSet::from([SCOPE.to_owned()]),
            }],
            FreshnessWindow {
                max_age: 1_000,
                max_future_skew: 10,
            },
        );
        let policy = RoutingPolicy {
            mode: RoutingMode::Dynamic,
            max_ttl: 500,
            revalidate_after: 60,
            configured_peers: ["alice", "bob", "carol"].into_iter().map(String::from).collect(),
            static_links: BTreeSet::new(),
        };
        let mut routing = RoutingState::new(SCOPE.to_owned(), gate, policy);
        let env = sign_envelope(&k_alice, "alice", SCOPE, obs.observed_at, encoded);
        routing.ingest(IngressPath::Sync, &env, BASE_NOW + 25).unwrap();

        let topo = routing.topology(BASE_NOW + 25);
        let mut down = BTreeSet::new();
        for peer in ["bob", "carol"] {
            if matches!(
                topo.links.get(&("alice".to_owned(), peer.to_owned())),
                Some(LinkStatus::Down)
            ) {
                down.insert(peer.to_owned());
            }
        }
        prop_assert_eq!(down.contains("bob"), !bob_responds);
        prop_assert_eq!(down.contains("carol"), !carol_responds);

        // Feed advisory down-set into B15 plan alongside a SendOnly peer ("dave") that B31 forbids.
        let remotes = vec![
            RemoteEntry { peer_id: "bob".to_owned(), priority: prio_bob },
            RemoteEntry { peer_id: "carol".to_owned(), priority: prio_carol },
            RemoteEntry { peer_id: "dave".to_owned(), priority: 0 },
        ];
        let mut policies = BTreeMap::new();
        policies.insert("bob".to_owned(), peer_policy("bob", PeerClass::FullyTrusted));
        policies.insert("carol".to_owned(), peer_policy("carol", PeerClass::AcceptSignedFrom));
        policies.insert("dave".to_owned(), peer_policy("dave", PeerClass::SendOnly));

        let advice = RoutingAdvice { down };
        let planned = plan(
            RequestId([9; 32]),
            &remotes,
            &policies,
            &BTreeSet::new(),
            Some(&advice),
            BASE_NOW + 25,
        );

        // B31 invariant: SendOnly peer "dave" is ALWAYS skipped regardless of priority 0.
        prop_assert!(!planned.order.contains(&"dave".to_owned()));
        prop_assert!(planned.skipped.contains(&("dave".to_owned(), SkipReason::ClassForbidsQuery)));

        // B24 -> B23 -> B15 invariant: a reachable peer is always ordered ahead of a down peer.
        if bob_responds && !carol_responds {
            prop_assert_eq!(planned.order, vec!["bob".to_owned(), "carol".to_owned()]);
        } else if !bob_responds && carol_responds {
            prop_assert_eq!(planned.order, vec!["carol".to_owned(), "bob".to_owned()]);
        }

        // Pruning after TTL clears stale observations cleanly.
        let pruned = routing.prune(obs.expires_at + 1);
        prop_assert_eq!(pruned, 1);
        prop_assert!(routing.topology(obs.expires_at + 1).links.is_empty());
    }
}

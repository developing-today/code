//! Cross-module property-based tests for federation slices B23
//! (`b23_routing_state`), B24 (`b24_topology_probe`), and B31
//! (`b31_peer_classes`).
//!
//! Producer run: 20261222-220624 (model: Gemini, UTC: 2026-12-22T22:06:24Z,
//! seed: Gemini|2026-12-22T22:06:24Z|2026-12-22T16:06:24-06:00).

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b23_routing_state::{
    LinkStatus, RouteObservation, RoutingMode, RoutingPolicy, RoutingState, changes,
};
use id_sync::federation::slices::b24_topology_probe::{
    ProbeConfig, ProbeError, Prober, RespondError, respond,
};
use id_sync::federation::slices::b31_peer_classes::{
    Decision, DenyReason, Direction, GateEvidence, Operation, PeerClass, PeerPolicy, decide,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, SignerAuthorization, sign_envelope,
};
use proptest::prelude::*;

fn link_status_strategy() -> impl Strategy<Value = LinkStatus> {
    prop_oneof![Just(LinkStatus::Reachable), Just(LinkStatus::Unreachable)]
}

fn peer_class_strategy() -> impl Strategy<Value = PeerClass> {
    prop_oneof![
        Just(PeerClass::FullyTrusted),
        Just(PeerClass::SendOnly),
        Just(PeerClass::AcceptSignedFrom),
        Just(PeerClass::Unknown),
    ]
}

fn direction_strategy() -> impl Strategy<Value = Direction> {
    prop_oneof![Just(Direction::Inbound), Just(Direction::Outbound)]
}

fn operation_strategy() -> impl Strategy<Value = Operation> {
    prop_oneof![
        Just(Operation::AcceptData),
        Just(Operation::SendData),
        Just(Operation::QueryRelay),
        Just(Operation::CompletenessAuthority),
        Just(Operation::CrossTenantAccess),
    ]
}

fn gate_evidence_strategy() -> impl Strategy<Value = GateEvidence> {
    (any::<bool>(), any::<bool>(), any::<bool>(), any::<bool>()).prop_map(
        |(signature_valid, signer_authorized, semantically_valid, scope_authorized)| GateEvidence {
            signature_valid,
            signer_authorized,
            semantically_valid,
            scope_authorized,
        },
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn b23_route_observation_encode_decode_roundtrip_and_malformed_rejection(
        observer in "[a-z][a-z0-9-]{0,12}",
        scope in "[a-z][a-z0-9/]{0,16}",
        observed_at in 0u64..=1_000_000,
        ttl in 1u64..=10_000,
        raw_links in prop::collection::btree_map("[a-z][a-z0-9-]{0,12}", link_status_strategy(), 0..=8),
    ) {
        let mut links = raw_links;
        links.remove(&observer);
        let obs = RouteObservation {
            observer: observer.clone(),
            scope,
            observed_at,
            expires_at: observed_at.saturating_add(ttl),
            links,
        };
        let encoded = obs.encode();
        prop_assert_eq!(RouteObservation::decode(&encoded), Some(obs.clone()));

        // Trailing byte must be rejected.
        let mut with_trailing = encoded.clone();
        with_trailing.push(0);
        prop_assert_eq!(RouteObservation::decode(&with_trailing), None);

        // Corrupted domain prefix must be rejected.
        let mut bad_domain = encoded;
        bad_domain[0] ^= 0xFF;
        prop_assert_eq!(RouteObservation::decode(&bad_domain), None);

        // Self-link must be rejected on decode.
        let mut self_obs = obs;
        self_obs.links.insert(observer, LinkStatus::Reachable);
        let self_encoded = self_obs.encode();
        prop_assert_eq!(RouteObservation::decode(&self_encoded), None);
    }

    #[test]
    fn b24_probe_lifecycle_feeds_b23_routing_state_and_detects_topology_changes(
        nonce1 in any::<[u8; 32]>(),
        nonce2 in any::<[u8; 32]>(),
        interval in 10u64..=100,
        jitter in 0u64..=20,
        timeout in 5u64..=40,
        ttl in 20u64..=120,
        now in 100u64..=10_000,
    ) {
        let key_a = SigningKey::from_bytes(&[51u8; 32]);
        let key_b = SigningKey::from_bytes(&[62u8; 32]);
        let scope = "mesh/core".to_owned();

        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), key_b.verifying_key());

        let cfg = ProbeConfig {
            interval,
            jitter,
            timeout,
            ttl,
        };
        let Ok(mut prober) = Prober::new(
            "peer-a".to_owned(),
            key_a.clone(),
            scope.clone(),
            cfg,
            peers,
            now,
        ) else {
            return Err(TestCaseError::fail("Prober::new failed on valid config"));
        };

        prop_assert_eq!(prober.due(now), vec!["peer-b".to_owned()]);
        let Ok(req1) = prober.start("peer-b", nonce1, now) else {
            return Err(TestCaseError::fail("Prober::start failed"));
        };
        prop_assert!(prober.in_flight("peer-b"));
        prop_assert_eq!(prober.start("peer-b", nonce1, now), Err(ProbeError::InFlight));

        // Responder checks target and expiry.
        prop_assert_eq!(
            respond(&key_b, "peer-c", &req1, &key_a.verifying_key(), now),
            Err(RespondError::NotForMe)
        );
        prop_assert_eq!(
            respond(&key_b, "peer-b", &req1, &key_a.verifying_key(), req1.expires_at),
            Err(RespondError::Expired)
        );

        let resp_time = now + 1;
        let Ok(resp1) = respond(&key_b, "peer-b", &req1, &key_a.verifying_key(), resp_time) else {
            return Err(TestCaseError::fail("respond failed on valid request"));
        };

        // Tampered nonce must be refused without clearing in_flight.
        let mut bad_nonce = resp1.clone();
        bad_nonce.nonce[0] ^= 0x01;
        prop_assert_eq!(prober.receive(&bad_nonce, resp_time), Err(ProbeError::WrongNonce));
        prop_assert!(prober.in_flight("peer-b"));

        // Tampered signature must be refused without clearing in_flight.
        let mut bad_sig = resp1.clone();
        bad_sig.signature[0] ^= 0x80;
        prop_assert_eq!(prober.receive(&bad_sig, resp_time), Err(ProbeError::BadSignature));
        prop_assert!(prober.in_flight("peer-b"));

        // Valid response marks peer-b reachable.
        prop_assert_eq!(prober.receive(&resp1, resp_time), Ok(()));
        prop_assert!(!prober.in_flight("peer-b"));
        let Some(obs1) = prober.observation(resp_time) else {
            return Err(TestCaseError::fail("expected observation after valid probe"));
        };
        prop_assert_eq!(obs1.links.get("peer-b"), Some(&LinkStatus::Reachable));

        // Feed B24 observation into B23 RoutingState via B32 envelope.
        let signers = vec![SignerAuthorization {
            identity: "peer-a".to_owned(),
            verifying_key: key_a.verifying_key().to_bytes(),
            scopes: BTreeSet::from([scope.clone()]),
        }];
        let gate = IngestGate::new(
            signers,
            FreshnessWindow {
                max_age: 1000,
                max_future_skew: 100,
            },
        );
        let static_link = ("peer-a".to_owned(), "peer-static".to_owned());
        let policy = RoutingPolicy {
            mode: RoutingMode::Dynamic,
            max_ttl: ttl.saturating_add(10),
            revalidate_after: interval,
            configured_peers: BTreeSet::from(["peer-a".to_owned(), "peer-b".to_owned()]),
            static_links: BTreeSet::from([static_link.clone()]),
        };
        let mut state = RoutingState::new(scope.clone(), gate, policy);
        let env1 = sign_envelope(&key_a, "peer-a", &scope, &obs1.encode(), [1u8; 32], resp_time);
        prop_assert_eq!(state.ingest(IngressPath::Local, &env1, resp_time), Ok(()));
        let topo1 = state.topology(resp_time);
        prop_assert!(topo1.links.contains(&("peer-a".to_owned(), "peer-b".to_owned())));
        prop_assert!(topo1.unobserved.is_empty());

        // Second probe times out -> peer-b becomes Unreachable -> B23 changes() reports vanished.
        let t2 = resp_time + 1;
        let Ok(req2) = prober.start("peer-b", nonce2, t2) else {
            return Err(TestCaseError::fail("second Prober::start failed"));
        };
        let timed_out = prober.expire(req2.expires_at);
        prop_assert_eq!(timed_out, vec!["peer-b".to_owned()]);
        let Some(obs2) = prober.observation(req2.expires_at) else {
            return Err(TestCaseError::fail("expected unreachable observation after timeout"));
        };
        prop_assert_eq!(obs2.links.get("peer-b"), Some(&LinkStatus::Unreachable));

        let env2 = sign_envelope(
            &key_a,
            "peer-a",
            &scope,
            &obs2.encode(),
            [2u8; 32],
            req2.expires_at,
        );
        prop_assert_eq!(
            state.ingest(IngressPath::Local, &env2, req2.expires_at),
            Ok(())
        );
        let topo2 = state.topology(req2.expires_at);
        let diff = changes(&topo1, &topo2);
        prop_assert!(diff.vanished.contains("peer-b"));
        prop_assert!(diff.links_lost.contains(&("peer-a".to_owned(), "peer-b".to_owned())));

        // Static rollback uses static links and validates nothing; Prober::disable drops state.
        state.set_mode(RoutingMode::Static);
        let static_topo = state.topology(req2.expires_at);
        prop_assert_eq!(static_topo.links, BTreeSet::from([static_link]));
        prop_assert!(state.validation_due(req2.expires_at).is_empty());

        prober.disable();
        prop_assert!(prober.due(req2.expires_at).is_empty());
        prop_assert!(prober.observation(req2.expires_at).is_none());
    }

    #[test]
    fn b31_peer_class_matrix_fail_closed_invariants(
        has_policy in any::<bool>(),
        class in peer_class_strategy(),
        ops in prop::collection::btree_set(operation_strategy(), 0..=5),
        relay_granted in any::<bool>(),
        valid_from in prop::option::of(0u64..=100),
        expires_at in prop::option::of(0u64..=100),
        now in 0u64..=100,
        operation in operation_strategy(),
        direction in direction_strategy(),
        gate in gate_evidence_strategy(),
    ) {
        let policy = has_policy.then(|| PeerPolicy {
            peer_id: "peer-x".to_owned(),
            class,
            operations: ops.clone(),
            relay_granted,
            scope: "mesh/core".to_owned(),
            policy_version: 1,
            valid_from,
            expires_at,
        });

        let verdict = decide(policy.as_ref(), operation, direction, &gate, now);

        // 1. Wrong direction always takes precedence.
        if direction != operation.direction() {
            prop_assert_eq!(verdict, Decision::Deny(DenyReason::WrongDirection));
            return Ok(());
        }

        // 2. Missing policy, expired/not-yet-valid policy, or Unknown class -> UnknownPeer.
        let in_force = policy.as_ref().is_some_and(|p| p.in_force_at(now));
        if !in_force || class == PeerClass::Unknown {
            prop_assert_eq!(verdict, Decision::Deny(DenyReason::UnknownPeer));
            return Ok(());
        }

        // 3. No peer class ever grants CompletenessAuthority or CrossTenantAccess.
        match operation {
            Operation::CompletenessAuthority | Operation::CrossTenantAccess => {
                prop_assert_eq!(verdict, Decision::Deny(DenyReason::NotGrantedByClass));
            }
            Operation::QueryRelay => {
                let expected = if class == PeerClass::AcceptSignedFrom {
                    Decision::Deny(DenyReason::ClassForbids)
                } else if relay_granted {
                    Decision::Allow
                } else {
                    Decision::Deny(DenyReason::NotGrantedByClass)
                };
                prop_assert_eq!(verdict, expected);
            }
            Operation::AcceptData => {
                if class == PeerClass::SendOnly {
                    prop_assert_eq!(verdict, Decision::Deny(DenyReason::ClassForbids));
                } else if !ops.contains(&Operation::AcceptData) {
                    prop_assert_eq!(verdict, Decision::Deny(DenyReason::NotConfigured));
                } else if !gate.passed() {
                    prop_assert_eq!(verdict, Decision::Deny(DenyReason::GateNotPassed));
                } else {
                    prop_assert_eq!(verdict, Decision::Allow);
                }
            }
            Operation::SendData => {
                if class == PeerClass::AcceptSignedFrom {
                    prop_assert_eq!(verdict, Decision::Deny(DenyReason::ClassForbids));
                } else if !ops.contains(&Operation::SendData) {
                    prop_assert_eq!(verdict, Decision::Deny(DenyReason::NotConfigured));
                } else {
                    prop_assert_eq!(verdict, Decision::Allow);
                }
            }
        }
    }
}

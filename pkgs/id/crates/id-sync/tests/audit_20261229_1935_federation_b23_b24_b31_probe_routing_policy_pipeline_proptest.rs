//! Cross-module property-based tests for the `id-sync` federation B23/B24/B31
//! topology probe, routing observation, and peer-class policy pipeline
//! (`b24_topology_probe` + `b31_peer_classes`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b24_topology_probe::{
    ProbeConfig, ProbeError, Prober, RespondError, respond,
};
use id_sync::federation::slices::b31_peer_classes::{
    Decision, DenyReason, Direction, GateEvidence, Operation, PeerClass, PeerPolicy, decide,
};
use proptest::prelude::*;

fn key_from_seed(seed: u8) -> SigningKey {
    let mut bytes = [0u8; 32];
    bytes.fill(seed.wrapping_add(97));
    bytes[0] = seed;
    bytes[31] = seed.wrapping_mul(37).wrapping_add(7);
    SigningKey::from_bytes(&bytes)
}

fn arb_operation() -> impl Strategy<Value = Operation> {
    prop_oneof![
        Just(Operation::AcceptData),
        Just(Operation::SendData),
        Just(Operation::QueryRelay),
        Just(Operation::CompletenessAuthority),
        Just(Operation::CrossTenantAccess),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(40))]

    #[test]
    fn prop_topology_probe_roundtrip_observation_expiry_and_disable(
        prober_seed in 1u8..=40u8,
        peer_seed in 41u8..=80u8,
        nonce in any::<[u8; 32]>(),
        start_at in 1_000u64..=5_000u64,
        rtt in 1u64..=9u64,
    ) {
        let prober_key = key_from_seed(prober_seed);
        let peer_key = key_from_seed(peer_seed);

        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), peer_key.verifying_key());

        let config = ProbeConfig {
            interval: 30,
            jitter: 5,
            timeout: 10,
            ttl: 60,
        };
        let mut prober = Prober::new(
            "peer-a".to_owned(),
            prober_key.clone(),
            "scope-prod".to_owned(),
            config,
            peers,
            start_at,
        )
        .expect("valid prober");

        let req = prober.start("peer-b", nonce, start_at).expect("start probe");
        prop_assert!(prober.in_flight("peer-b"));
        prop_assert_eq!(prober.in_flight_count(), 1);

        // Wrong target responder is refused.
        let wrong_target = respond(
            &peer_key,
            "peer-other",
            &req,
            &prober_key.verifying_key(),
            start_at + rtt,
        );
        prop_assert_eq!(wrong_target, Err(RespondError::NotForMe));

        // Valid response produces fresh evidence and a route observation.
        let reply_at = start_at + rtt;
        let resp = respond(
            &peer_key,
            "peer-b",
            &req,
            &prober_key.verifying_key(),
            reply_at,
        )
        .expect("respond succeeds");

        prober.receive(&resp, reply_at).expect("receive response");
        prop_assert!(!prober.in_flight("peer-b"));
        prop_assert_eq!(prober.fresh_evidence_count(reply_at), 1);
        let ev = prober.evidence("peer-b", reply_at).expect("evidence present");
        prop_assert!(ev.is_fresh(reply_at));
        prop_assert!(prober.observation(reply_at).is_some());

        // After TTL expires, evidence is no longer fresh.
        let after_ttl = reply_at + config.ttl;
        prop_assert!(!ev.is_fresh(after_ttl));
        prop_assert_eq!(prober.fresh_evidence_count(after_ttl), 0);

        // Disabling the prober blocks new probes until re-enabled.
        prober.disable();
        prop_assert!(!prober.is_enabled());
        prop_assert_eq!(
            prober.start("peer-b", nonce, after_ttl),
            Err(ProbeError::Disabled)
        );
        prober.enable(after_ttl);
        prop_assert!(prober.is_enabled());
    }

    #[test]
    fn prop_peer_class_policy_direction_window_and_gate_invariants(
        op in arb_operation(),
        now in 1_000u64..=5_000u64,
        relay_granted in any::<bool>(),
    ) {
        let mut all_ops = BTreeSet::new();
        all_ops.insert(Operation::AcceptData);
        all_ops.insert(Operation::SendData);
        all_ops.insert(Operation::QueryRelay);
        all_ops.insert(Operation::CompletenessAuthority);
        all_ops.insert(Operation::CrossTenantAccess);

        let policy = PeerPolicy {
            peer_id: "peer-b".to_owned(),
            class: PeerClass::FullyTrusted,
            operations: all_ops,
            relay_granted,
            scope: "scope-prod".to_owned(),
            policy_version: 1,
            valid_from: Some(now),
            expires_at: Some(now + 100),
        };
        let dir = op.direction();
        let wrong_dir = match dir {
            Direction::Inbound => Direction::Outbound,
            Direction::Outbound => Direction::Inbound,
        };

        // Wrong direction always fails with WrongDirection.
        prop_assert_eq!(
            decide(Some(&policy), op, wrong_dir, &GateEvidence::all_pass(), now),
            Decision::Deny(DenyReason::WrongDirection)
        );

        // Outside the validity window [valid_from, expires_at), peer is treated as UnknownPeer.
        prop_assert_eq!(
            decide(Some(&policy), op, dir, &GateEvidence::all_pass(), now - 1),
            Decision::Deny(DenyReason::UnknownPeer)
        );
        prop_assert_eq!(
            decide(Some(&policy), op, dir, &GateEvidence::all_pass(), now + 100),
            Decision::Deny(DenyReason::UnknownPeer)
        );

        // Failed gate denies AcceptData even for FullyTrusted.
        prop_assert_eq!(
            decide(
                Some(&policy),
                Operation::AcceptData,
                Direction::Inbound,
                &GateEvidence::default(),
                now,
            ),
            Decision::Deny(DenyReason::GateNotPassed)
        );

        // QueryRelay requires explicit relay_granted even for FullyTrusted.
        let relay_dec = decide(
            Some(&policy),
            Operation::QueryRelay,
            Direction::Outbound,
            &GateEvidence::all_pass(),
            now,
        );
        prop_assert_eq!(relay_dec.is_allowed(), relay_granted);
    }
}

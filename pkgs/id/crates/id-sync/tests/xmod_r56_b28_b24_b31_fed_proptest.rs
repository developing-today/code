#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Cross-module property-based tests for `federation::slices::b28_takeover_response`,
//! `b24_topology_probe`, and `b31_peer_classes` (Run 56, Refs #4406).

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b23_routing_state::LinkStatus;
use id_sync::federation::slices::b24_topology_probe::{
    ConfigError, ProbeConfig, Prober, REQUEST_DOMAIN, RESPONSE_DOMAIN, RespondError, respond,
};
use id_sync::federation::slices::b28_takeover_response::{
    Cause, Declaration, IncidentKind, TakeoverError, TakeoverResponder,
};
use id_sync::federation::slices::b31_peer_classes::{
    Decision, DenyReason, Direction, GateEvidence, Operation, PeerClass, PeerPolicy, decide,
};
use proptest::prelude::*;

fn id32(seed: u64, tag: u8) -> [u8; 32] {
    let mut out = [tag; 32];
    out[..8].copy_from_slice(&seed.to_be_bytes());
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_b28_takeover_responder_enroll_admit_declare_and_blast_radius(
        key_seed in 1u8..200,
        obj_seed in any::<u64>(),
        enrolled_at in 100u64..10_000,
        admit_delta in 1u64..100,
        hostile_takeover in any::<bool>(),
    ) {
        let sk = SigningKey::from_bytes(&[key_seed; 32]);
        let key_bytes = sk.verifying_key().to_bytes();
        let server = "srv-alpha";
        let obj_id = id32(obj_seed, 0xaa);

        let mut resp = TakeoverResponder::new();
        prop_assert_eq!(resp.server_count(), 0);
        prop_assert!(!resp.is_server_enrolled(server));

        resp.enroll_server(server, key_bytes, enrolled_at)
            .expect("enroll succeeds");
        prop_assert_eq!(resp.server_count(), 1);
        prop_assert!(resp.is_server_enrolled(server));

        // Duplicate enrollment fails.
        prop_assert!(matches!(
            resp.enroll_server(server, key_bytes, enrolled_at + 1),
            Err(TakeoverError::DuplicateServer(_))
        ));

        let admitted_at = enrolled_at + admit_delta;
        resp.admit(
            "rec-1",
            obj_id,
            key_bytes,
            server,
            admitted_at,
            Some(admitted_at),
            b"signed-payload".to_vec(),
        )
        .expect("admit succeeds");

        let kind = if hostile_takeover {
            IncidentKind::ServerTakeover
        } else {
            let mut keys = BTreeSet::new();
            keys.insert(key_bytes);
            IncidentKind::KeyCompromise { keys }
        };

        let blast = resp
            .declare(
                Declaration {
                    incident_id: "inc-1".to_owned(),
                    server: server.to_owned(),
                    kind,
                    suspected_from: enrolled_at,
                },
                admitted_at + 5,
            )
            .expect("incident declaration succeeds");

        prop_assert_eq!(blast.incident_id.clone(), "inc-1");
        prop_assert_eq!(blast.record_count(), 1);
        prop_assert_eq!(blast.object_count(), 1);
        prop_assert!(!blast.is_empty());
        prop_assert!(blast.objects.contains(&obj_id));
        prop_assert_eq!(blast.cause.server_hostile(), hostile_takeover);
        prop_assert_eq!(resp.incident_count(), 1);
        prop_assert_eq!(
            resp.hostile_incident_count(),
            usize::from(hostile_takeover)
        );
        prop_assert!(resp.decision(&key_bytes, server, admitted_at + 5).is_err());

        let inc = resp.incident("inc-1").unwrap();
        prop_assert!(inc.touches(&key_bytes, server));
        prop_assert_eq!(
            inc.cause,
            if hostile_takeover {
                Cause::ServerTakeover
            } else {
                Cause::KeyCompromise
            }
        );
    }

    #[test]
    fn prop_b24_topology_probe_roundtrip_evidence_and_expiry(
        prober_seed in 1u8..100,
        target_seed in 101u8..200,
        nonce in any::<[u8; 32]>(),
        now in 1_000u64..50_000,
        timeout in 5u64..60,
        ttl in 60u64..600,
    ) {
        let prober_sk = SigningKey::from_bytes(&[prober_seed; 32]);
        let target_sk = SigningKey::from_bytes(&[target_seed; 32]);

        // Zero timeout/ttl rejected.
        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), target_sk.verifying_key());
        prop_assert_eq!(
            Prober::new(
                "peer-a".to_owned(),
                prober_sk.clone(),
                "scope-1".to_owned(),
                ProbeConfig {
                    interval: 30,
                    jitter: 0,
                    timeout: 0,
                    ttl,
                },
                peers.clone(),
                now,
            )
            .unwrap_err(),
            ConfigError::ZeroDuration
        );

        let mut prober = Prober::new(
            "peer-a".to_owned(),
            prober_sk.clone(),
            "scope-1".to_owned(),
            ProbeConfig {
                interval: 30,
                jitter: 0,
                timeout,
                ttl,
            },
            peers,
            now,
        )
        .expect("valid prober");

        prop_assert!(prober.is_enabled());
        prop_assert_eq!(prober.peer_count(), 1);
        prop_assert_eq!(prober.due(now), vec!["peer-b".to_owned()]);

        let req = prober.start("peer-b", nonce, now).expect("probe starts");
        prop_assert!(req.preimage().starts_with(REQUEST_DOMAIN));
        prop_assert!(prober.in_flight("peer-b"));
        prop_assert_eq!(prober.in_flight_count(), 1);

        // Wrong target rejects with NotForMe.
        prop_assert_eq!(
            respond(&target_sk, "peer-other", &req, &prober_sk.verifying_key(), now + 1),
            Err(RespondError::NotForMe)
        );

        let resp = respond(&target_sk, "peer-b", &req, &prober_sk.verifying_key(), now + 1)
            .expect("target responds");
        prop_assert!(resp.preimage().starts_with(RESPONSE_DOMAIN));

        prober.receive(&resp, now + 1).expect("prober accepts response");
        prop_assert!(!prober.in_flight("peer-b"));
        prop_assert_eq!(prober.fresh_evidence_count(now + 1), 1);

        let ev = prober.evidence("peer-b", now + 1).unwrap();
        prop_assert_eq!(ev.status, LinkStatus::Reachable);
        prop_assert!(ev.is_fresh(now + 1));
        prop_assert_eq!(ev.remaining_ttl(now + 1), ttl);
        prop_assert!(!ev.is_fresh(now + 1 + ttl));

        let obs = prober.observation(now + 1).unwrap();
        prop_assert_eq!(obs.links.get("peer-b"), Some(&LinkStatus::Reachable));

        prober.disable();
        prop_assert!(!prober.is_enabled());
        prop_assert!(prober.due(now + ttl).is_empty());
        prober.enable(now + ttl);
        prop_assert!(prober.is_enabled());
    }

    #[test]
    fn prop_b31_peer_classes_gate_and_direction_invariants(
        sig_ok in any::<bool>(),
        signer_ok in any::<bool>(),
        sem_ok in any::<bool>(),
        scope_ok in any::<bool>(),
        now in 100u64..10_000,
    ) {
        let gate = GateEvidence {
            signature_valid: sig_ok,
            signer_authorized: signer_ok,
            semantically_valid: sem_ok,
            scope_authorized: scope_ok,
        };
        let all_ok = sig_ok && signer_ok && sem_ok && scope_ok;
        prop_assert_eq!(gate.passed(), all_ok);
        prop_assert_eq!(
            gate.failed_count(),
            usize::from(!sig_ok)
                + usize::from(!signer_ok)
                + usize::from(!sem_ok)
                + usize::from(!scope_ok)
        );

        let mut ops = BTreeSet::new();
        ops.insert(Operation::AcceptData);
        ops.insert(Operation::SendData);

        let policy = PeerPolicy {
            peer_id: "peer-1".to_owned(),
            class: PeerClass::FullyTrusted,
            operations: ops,
            relay_granted: false,
            scope: "scope-1".to_owned(),
            policy_version: 1,
            valid_from: Some(now - 10),
            expires_at: Some(now + 10),
        };
        prop_assert!(policy.in_force_at(now));
        prop_assert!(!policy.in_force_at(now + 10));

        // Wrong direction is always denied before policy/gate checks.
        prop_assert_eq!(
            decide(Some(&policy), Operation::AcceptData, Direction::Outbound, &GateEvidence::all_pass(), now),
            Decision::Deny(DenyReason::WrongDirection)
        );

        // Missing or expired policy denies with UnknownPeer.
        prop_assert_eq!(
            decide(None, Operation::AcceptData, Direction::Inbound, &GateEvidence::all_pass(), now),
            Decision::Deny(DenyReason::UnknownPeer)
        );
        prop_assert_eq!(
            decide(Some(&policy), Operation::AcceptData, Direction::Inbound, &GateEvidence::all_pass(), now + 10),
            Decision::Deny(DenyReason::UnknownPeer)
        );

        // FullyTrusted inbound AcceptData succeeds iff full gate passes.
        let d = decide(Some(&policy), Operation::AcceptData, Direction::Inbound, &gate, now);
        prop_assert_eq!(d.is_allowed(), all_ok);

        // SendOnly denies inbound AcceptData even with full gate.
        let send_only = PeerPolicy {
            class: PeerClass::SendOnly,
            ..policy
        };
        prop_assert!(!decide(
            Some(&send_only),
            Operation::AcceptData,
            Direction::Inbound,
            &GateEvidence::all_pass(),
            now,
        )
        .is_allowed());
    }
}

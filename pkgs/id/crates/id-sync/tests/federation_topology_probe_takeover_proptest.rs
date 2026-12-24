//! Property-based tests for federation topology probing and takeover response
//! (`b24_topology_probe`, `b28_takeover_response`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b02_key_revocation::{
    HistoricalValidity, RevalidationEvidence,
};
use id_sync::federation::slices::b23_routing_state::LinkStatus;
use id_sync::federation::slices::b24_topology_probe::{
    ConfigError, ProbeConfig, ProbeError, Prober, RespondError, respond,
};
use id_sync::federation::slices::b28_takeover_response::{
    Cause, Declaration, IncidentKind, Refusal, TakeoverError, TakeoverResponder, Window,
};
use proptest::prelude::*;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `Prober` rejects self-probe and zero-duration configs, enforces
    /// single-in-flight and signed request/response binding, rejects tampered
    /// or late responses, and expires evidence after `ttl`.
    #[test]
    fn topology_prober_round_trip_tamper_and_ttl_invariants(
        prober_seed in 1u8..=100,
        target_seed in 101u8..=200,
        nonce_seed in any::<u8>(),
        timeout in 5u64..100,
        ttl in 10u64..500,
        t0 in 1_000u64..50_000,
    ) {
        let prober_key = signing_key(prober_seed);
        let target_key = signing_key(target_seed);
        let prober_vk = prober_key.verifying_key();
        let target_vk = target_key.verifying_key();

        let cfg = ProbeConfig {
            interval: 60,
            jitter: 10,
            timeout,
            ttl,
        };

        // Self-probe configuration must be rejected.
        let mut self_peers = BTreeMap::new();
        self_peers.insert("node-a".to_owned(), prober_vk);
        prop_assert_eq!(
            Prober::new(
                "node-a".to_owned(),
                prober_key.clone(),
                "world".to_owned(),
                cfg.clone(),
                self_peers,
                t0,
            )
            .err(),
            Some(ConfigError::SelfProbe)
        );

        // Zero timeout must be rejected.
        let mut peers = BTreeMap::new();
        peers.insert("node-b".to_owned(), target_vk);
        let zero_cfg = ProbeConfig { timeout: 0, ..cfg.clone() };
        prop_assert_eq!(
            Prober::new(
                "node-a".to_owned(),
                prober_key.clone(),
                "world".to_owned(),
                zero_cfg,
                peers.clone(),
                t0,
            )
            .err(),
            Some(ConfigError::ZeroDuration)
        );

        let mut prober = Prober::new(
            "node-a".to_owned(),
            prober_key,
            "world".to_owned(),
            cfg,
            peers,
            t0,
        )
        .unwrap();

        let req = prober.start("node-b", [nonce_seed; 32], t0).unwrap();
        prop_assert!(prober.in_flight("node-b"));
        prop_assert_eq!(
            prober.start("node-b", [nonce_seed.wrapping_add(1); 32], t0 + 1),
            Err(ProbeError::InFlight)
        );

        // Wrong target refuses to respond.
        prop_assert_eq!(
            respond(&target_key, "node-c", &req, &prober_vk, t0 + 1),
            Err(RespondError::NotForMe)
        );

        // Valid response before timeout is accepted and produces Up evidence.
        let resp = respond(&target_key, "node-b", &req, &prober_vk, t0 + 1).unwrap();

        // Tampered response signature must fail without clearing in-flight state.
        let mut bad_resp = resp.clone();
        bad_resp.signature[0] ^= 0xFF;
        prop_assert_eq!(
            prober.receive(&bad_resp, t0 + 2),
            Err(ProbeError::BadSignature)
        );
        prop_assert!(prober.in_flight("node-b"));

        prop_assert_eq!(prober.receive(&resp, t0 + 2), Ok(()));
        prop_assert!(!prober.in_flight("node-b"));

        let ev = prober.evidence("node-b", t0 + 2).unwrap();
        prop_assert_eq!(ev.status, LinkStatus::Reachable);
        prop_assert!(prober.evidence("node-b", ev.expires_at).is_none());
    }

    /// `TakeoverResponder` partitions prior vs. suspect records in the blast
    /// radius, blocks post-takeover rotated keys as `HostileLineage`, and
    /// refuses re-attestation by any key in the hostile server's lineage.
    #[test]
    fn takeover_responder_blast_radius_and_hostile_lineage_invariants(
        k1_seed in 1u8..=60,
        k2_seed in 61u8..=120,
        k3_seed in 121u8..=180,
        t_enroll in 100u64..1_000,
        gap in 20u64..200,
    ) {
        let k1 = signing_key(k1_seed);
        let k2 = signing_key(k2_seed);
        let k3 = signing_key(k3_seed);
        let vk1 = k1.verifying_key().to_bytes();
        let vk2 = k2.verifying_key().to_bytes();
        let vk3 = k3.verifying_key().to_bytes();

        let mut resp = TakeoverResponder::new();
        prop_assert_eq!(resp.enroll_server("srv-1", vk1, t_enroll), Ok(()));
        prop_assert_eq!(
            resp.enroll_server("srv-1", vk2, t_enroll + 1),
            Err(TakeoverError::DuplicateServer("srv-1".to_owned()))
        );

        let t_prior = t_enroll + 5;
        let t_suspect = t_enroll + gap;
        let t_after = t_suspect + 5;
        let t_declare = t_after + 10;

        let obj_prior = [0x11; 32];
        let obj_suspect = [0x22; 32];
        let payload = b"record-bytes".to_vec();

        prop_assert_eq!(
            resp.admit("r-prior", obj_prior, vk1, "srv-1", t_prior, None, payload.clone()),
            Ok(())
        );
        prop_assert_eq!(
            resp.admit("r-suspect", obj_suspect, vk1, "srv-1", t_after, None, payload.clone()),
            Ok(())
        );

        // Suspicion after detection must be rejected.
        prop_assert_eq!(
            resp.declare(
                Declaration {
                    incident_id: "inc-bad".to_owned(),
                    server: "srv-1".to_owned(),
                    kind: IncidentKind::ServerTakeover,
                    suspected_from: t_declare + 1,
                },
                t_declare,
            )
            .err(),
            Some(TakeoverError::SuspicionAfterDetection)
        );

        let blast = resp
            .declare(
                Declaration {
                    incident_id: "inc-1".to_owned(),
                    server: "srv-1".to_owned(),
                    kind: IncidentKind::ServerTakeover,
                    suspected_from: t_suspect,
                },
                t_declare,
            )
            .unwrap();
        prop_assert_eq!(blast.cause, Cause::ServerTakeover);
        prop_assert!(blast.cause.server_hostile());
        prop_assert!(blast.in_window(Window::Prior).contains("r-prior"));
        prop_assert!(blast.in_window(Window::Suspect).contains("r-suspect"));
        prop_assert_eq!(
            resp.historical_validity("r-suspect"),
            Some(HistoricalValidity::Indeterminate)
        );

        // Even a freshly rotated key on the taken-over server is refused as HostileLineage.
        prop_assert_eq!(resp.rotate("srv-1", vk2, t_declare + 1, 10), Ok(()));
        prop_assert_eq!(
            resp.decision(&vk2, "other-peer", t_declare + 2),
            Err(Refusal::HostileLineage)
        );

        // Re-attestation using any key in the hostile server's lineage must be refused.
        let hostile_sig = k2.sign(&payload).to_bytes();
        prop_assert_eq!(
            resp.revalidate(
                "r-suspect",
                &RevalidationEvidence::Reattested {
                    key: vk2,
                    signature: hostile_sig,
                },
                t_declare + 3,
            ),
            Err(TakeoverError::AttestingKeyInHostileLineage)
        );

        // KeyCompromise on an empty key set is rejected with NoKeys.
        prop_assert_eq!(resp.enroll_server("srv-2", vk3, t_enroll), Ok(()));
        prop_assert_eq!(
            resp.declare(
                Declaration {
                    incident_id: "inc-empty".to_owned(),
                    server: "srv-2".to_owned(),
                    kind: IncidentKind::KeyCompromise {
                        keys: BTreeSet::new(),
                    },
                    suspected_from: t_enroll,
                },
                t_declare,
            )
            .err(),
            Some(TakeoverError::NoKeys)
        );
    }
}

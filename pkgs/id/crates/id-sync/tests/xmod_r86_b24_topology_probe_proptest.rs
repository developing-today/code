//! Property-based tests for `id_sync::federation::slices::b24_topology_probe`:
//! `Prober::new` config validation, `start`/`respond`/`receive` cryptographic
//! round-trip and tamper rejection (`RespondError`, `ProbeError`), timeout
//! `expire` transitions to `Unreachable`, `observation` expiry bounds, and
//! `disable`/`enable` rollback invariants.
//!
//! Refs #4406

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b23_routing_state::LinkStatus;
use id_sync::federation::slices::b24_topology_probe::{
    ConfigError, Evidence, ProbeConfig, ProbeError, Prober, RespondError, respond,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn prober_config_validation_rejects_self_probe_and_zero_durations(
        me_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        interval in any::<u64>(),
        jitter in any::<u64>(),
        positive in 1u64..10_000u64,
        now in any::<u64>(),
    ) {
        let me_key = SigningKey::from_bytes(&me_seed);
        let peer_key = SigningKey::from_bytes(&peer_seed);

        let mut self_peers = BTreeMap::new();
        self_peers.insert("node-a".to_owned(), peer_key.verifying_key());
        let valid_cfg = ProbeConfig {
            interval,
            jitter,
            timeout: positive,
            ttl: positive,
        };
        prop_assert_eq!(
            Prober::new("node-a".to_owned(), me_key.clone(), "s".to_owned(), valid_cfg, self_peers, now)
                .unwrap_err(),
            ConfigError::SelfProbe
        );

        let mut ok_peers = BTreeMap::new();
        ok_peers.insert("node-b".to_owned(), peer_key.verifying_key());

        let zero_timeout = ProbeConfig { timeout: 0, ..valid_cfg };
        prop_assert_eq!(
            Prober::new("node-a".to_owned(), me_key.clone(), "s".to_owned(), zero_timeout, ok_peers.clone(), now)
                .unwrap_err(),
            ConfigError::ZeroDuration
        );

        let zero_ttl = ProbeConfig { ttl: 0, ..valid_cfg };
        prop_assert_eq!(
            Prober::new("node-a".to_owned(), me_key, "s".to_owned(), zero_ttl, ok_peers, now)
                .unwrap_err(),
            ConfigError::ZeroDuration
        );
    }

    #[test]
    fn probe_round_trip_tamper_rejection_and_rollback(
        prober_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        wrong_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        scope in "[a-z0-9._-]{1,24}",
        sent_at in 100u64..1_000_000u64,
        timeout in 5u64..1_000u64,
        ttl in 5u64..10_000u64,
        jitter in 0u64..100u64,
    ) {
        prop_assume!(peer_seed != wrong_seed);
        let prober_key = SigningKey::from_bytes(&prober_seed);
        let peer_key = SigningKey::from_bytes(&peer_seed);
        let wrong_key = SigningKey::from_bytes(&wrong_seed);

        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), peer_key.verifying_key());

        let cfg = ProbeConfig {
            interval: 60,
            jitter,
            timeout,
            ttl,
        };
        let mut prober = Prober::new(
            "peer-a".to_owned(),
            prober_key.clone(),
            scope.clone(),
            cfg,
            peers,
            sent_at,
        )
        .expect("valid prober");

        prop_assert_eq!(prober.due(sent_at), vec!["peer-b".to_owned()]);
        prop_assert_eq!(prober.start("unknown", nonce, sent_at), Err(ProbeError::UnknownPeer));

        let req = prober.start("peer-b", nonce, sent_at).expect("start succeeds");
        prop_assert!(prober.in_flight("peer-b"));
        prop_assert_eq!(prober.in_flight_count(), 1);
        prop_assert_eq!(prober.start("peer-b", nonce, sent_at), Err(ProbeError::InFlight));

        // respond error checks: NotForMe, BadSignature, Expired
        prop_assert_eq!(
            respond(&peer_key, "other-peer", &req, &prober_key.verifying_key(), sent_at),
            Err(RespondError::NotForMe)
        );
        prop_assert_eq!(
            respond(&peer_key, "peer-b", &req, &wrong_key.verifying_key(), sent_at),
            Err(RespondError::BadSignature)
        );
        prop_assert_eq!(
            respond(&peer_key, "peer-b", &req, &prober_key.verifying_key(), req.expires_at),
            Err(RespondError::Expired)
        );

        let resp_at = sent_at + 1;
        let recv_at = sent_at + 2;
        let resp = respond(&peer_key, "peer-b", &req, &prober_key.verifying_key(), resp_at)
            .expect("valid respond");

        // Tampered responses are refused without clearing in_flight
        let mut bad_prober = resp.clone();
        bad_prober.prober = "other".to_owned();
        prop_assert_eq!(prober.receive(&bad_prober, recv_at), Err(ProbeError::WrongProber));

        let mut bad_scope = resp.clone();
        bad_scope.scope = format!("{scope}-x");
        prop_assert_eq!(prober.receive(&bad_scope, recv_at), Err(ProbeError::WrongScope));

        let mut bad_nonce = resp.clone();
        bad_nonce.nonce[0] ^= 0xFF;
        prop_assert_eq!(prober.receive(&bad_nonce, recv_at), Err(ProbeError::WrongNonce));

        let mut bad_digest = resp.clone();
        bad_digest.request_digest[0] ^= 0xFF;
        prop_assert_eq!(prober.receive(&bad_digest, recv_at), Err(ProbeError::WrongRequest));

        prop_assert_eq!(prober.receive(&resp, req.expires_at), Err(ProbeError::Late));
        prop_assert_eq!(prober.receive(&resp, sent_at), Err(ProbeError::BadTime));

        let mut bad_sig = resp.clone();
        bad_sig.signature[0] ^= 0xFF;
        prop_assert_eq!(prober.receive(&bad_sig, recv_at), Err(ProbeError::BadSignature));

        // Still in flight after all refusals
        prop_assert!(prober.in_flight("peer-b"));

        // Valid receive succeeds and records Reachable evidence
        prop_assert_eq!(prober.receive(&resp, recv_at), Ok(()));
        prop_assert!(!prober.in_flight("peer-b"));
        prop_assert_eq!(prober.receive(&resp, recv_at), Err(ProbeError::Unsolicited));

        let ev: Evidence = prober.evidence("peer-b", recv_at).expect("fresh evidence");
        prop_assert_eq!(ev.status, LinkStatus::Reachable);
        prop_assert_eq!(ev.observed_at, recv_at);
        prop_assert_eq!(ev.expires_at, recv_at.saturating_add(ttl));
        prop_assert!(ev.is_fresh(recv_at));
        prop_assert!(!ev.is_fresh(ev.expires_at));
        prop_assert_eq!(ev.remaining_ttl(recv_at), ttl);
        prop_assert_eq!(ev.remaining_ttl(ev.expires_at), 0);

        let obs = prober.observation(recv_at).expect("observation present");
        prop_assert_eq!(obs.observer, "peer-a");
        prop_assert_eq!(obs.scope, scope);
        prop_assert_eq!(obs.expires_at, ev.expires_at);
        prop_assert_eq!(obs.links.get("peer-b"), Some(&LinkStatus::Reachable));
        prop_assert_eq!(prober.observation(ev.expires_at), None);

        // Disable clears evidence and rejects new probes; enable restores due list
        prober.disable();
        prop_assert!(!prober.is_enabled());
        prop_assert_eq!(prober.peer_count(), 1);
        prop_assert_eq!(prober.fresh_evidence_count(recv_at), 0);
        prop_assert!(prober.due(recv_at).is_empty());
        prop_assert_eq!(prober.start("peer-b", nonce, recv_at), Err(ProbeError::Disabled));

        let resume_at = recv_at.saturating_add(10);
        prober.enable(resume_at);
        prop_assert!(prober.is_enabled());
        prop_assert_eq!(prober.due(resume_at), vec!["peer-b".to_owned()]);
    }

    #[test]
    fn expire_marks_timed_out_probes_unreachable(
        prober_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        sent_at in 10u64..100_000u64,
        timeout in 1u64..1_000u64,
        ttl in 1u64..1_000u64,
    ) {
        let prober_key = SigningKey::from_bytes(&prober_seed);
        let peer_key = SigningKey::from_bytes(&peer_seed);
        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), peer_key.verifying_key());

        let cfg = ProbeConfig {
            interval: 60,
            jitter: 0,
            timeout,
            ttl,
        };
        let mut prober = Prober::new("peer-a".to_owned(), prober_key, "s".to_owned(), cfg, peers, sent_at)
            .expect("valid prober");
        let req = prober.start("peer-b", nonce, sent_at).expect("start");

        // Before expires_at, expire removes nothing
        prop_assert!(prober.expire(req.expires_at - 1).is_empty());
        prop_assert!(prober.in_flight("peer-b"));

        // At expires_at, peer is marked Unreachable
        prop_assert_eq!(prober.expire(req.expires_at), vec!["peer-b".to_owned()]);
        prop_assert!(!prober.in_flight("peer-b"));
        let ev = prober.evidence("peer-b", req.expires_at).expect("unreachable evidence");
        prop_assert_eq!(ev.status, LinkStatus::Unreachable);
        prop_assert_eq!(ev.observed_at, req.expires_at);
        prop_assert_eq!(ev.expires_at, req.expires_at.saturating_add(ttl));
    }
}

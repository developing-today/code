//! Property-based tests for [`id_sync::federation::slices::b24_topology_probe`].
//!
//! Covers [`Prober::new`] config validation (`SelfProbe`, `ZeroDuration`),
//! [`respond`] target/signature/expiry enforcement, [`Prober::receive`] refusal
//! matrix (unsolicited, wrong prober/scope/nonce/request, late, bad time, bad
//! signature) with zero state mutation on refusal, [`Prober::expire`] timeout
//! handling and B23 [`RouteObservation`] min-TTL calculation, and
//! [`Prober::disable`]/[`Prober::enable`] rollback semantics.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b23_routing_state::LinkStatus;
use id_sync::federation::slices::b24_topology_probe::{
    ConfigError, ProbeConfig, ProbeError, Prober, RespondError, respond,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prober_new_enforces_no_self_probe_and_positive_durations(
        prober_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        interval in 1_u64..=1_000_u64,
        jitter in 0_u64..=100_u64,
        timeout in 1_u64..=500_u64,
        ttl in 1_u64..=2_000_u64,
        now in 0_u64..=10_000_u64,
    ) {
        let prober_sk = SigningKey::from_bytes(&prober_seed);
        let peer_sk = SigningKey::from_bytes(&peer_seed);

        // Self-probe rejected
        let mut self_peers = BTreeMap::new();
        self_peers.insert("node-a".to_owned(), prober_sk.verifying_key());
        prop_assert_eq!(
            Prober::new(
                "node-a".to_owned(),
                prober_sk.clone(),
                "scope-1".to_owned(),
                ProbeConfig { interval, jitter, timeout, ttl },
                self_peers,
                now,
            )
            .unwrap_err(),
            ConfigError::SelfProbe
        );

        let mut peers = BTreeMap::new();
        peers.insert("node-b".to_owned(), peer_sk.verifying_key());

        // Zero timeout rejected
        prop_assert_eq!(
            Prober::new(
                "node-a".to_owned(),
                prober_sk.clone(),
                "scope-1".to_owned(),
                ProbeConfig { interval, jitter, timeout: 0, ttl },
                peers.clone(),
                now,
            )
            .unwrap_err(),
            ConfigError::ZeroDuration
        );

        // Zero TTL rejected
        prop_assert_eq!(
            Prober::new(
                "node-a".to_owned(),
                prober_sk.clone(),
                "scope-1".to_owned(),
                ProbeConfig { interval, jitter, timeout, ttl: 0 },
                peers.clone(),
                now,
            )
            .unwrap_err(),
            ConfigError::ZeroDuration
        );

        // Valid config initializes cleanly
        let prober = Prober::new(
            "node-a".to_owned(),
            prober_sk,
            "scope-1".to_owned(),
            ProbeConfig { interval, jitter, timeout, ttl },
            peers,
            now,
        )
        .expect("valid prober");

        prop_assert!(prober.is_enabled());
        prop_assert_eq!(prober.peer_count(), 1);
        prop_assert_eq!(prober.in_flight_count(), 0);
        prop_assert_eq!(prober.fresh_evidence_count(now), 0);
        prop_assert!(prober.observation(now).is_none());
        prop_assert_eq!(prober.due(now), vec!["node-b".to_owned()]);
    }

    #[test]
    fn respond_enforces_target_signature_and_expiry_boundaries(
        prober_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        wrong_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        start_at in 100_u64..=5_000_u64,
        timeout in 5_u64..=500_u64,
    ) {
        prop_assume!(prober_seed != wrong_seed);

        let prober_sk = SigningKey::from_bytes(&prober_seed);
        let peer_sk = SigningKey::from_bytes(&peer_seed);
        let wrong_sk = SigningKey::from_bytes(&wrong_seed);

        let mut peers = BTreeMap::new();
        peers.insert("node-b".to_owned(), peer_sk.verifying_key());
        let mut prober = Prober::new(
            "node-a".to_owned(),
            prober_sk.clone(),
            "scope-main".to_owned(),
            ProbeConfig { interval: 30, jitter: 10, timeout, ttl: 120 },
            peers,
            start_at,
        )
        .expect("prober");

        let req = prober.start("node-b", nonce, start_at).expect("start");
        prop_assert_eq!(req.expires_at, start_at + timeout);

        // Wrong target identity -> NotForMe
        prop_assert_eq!(
            respond(&peer_sk, "node-other", &req, &prober_sk.verifying_key(), start_at),
            Err(RespondError::NotForMe)
        );

        // Wrong prober verifying key -> BadSignature
        prop_assert_eq!(
            respond(&peer_sk, "node-b", &req, &wrong_sk.verifying_key(), start_at),
            Err(RespondError::BadSignature)
        );

        // Tampered request signature -> BadSignature
        let mut bad_req = req.clone();
        bad_req.signature[0] ^= 0x01;
        prop_assert_eq!(
            respond(&peer_sk, "node-b", &bad_req, &prober_sk.verifying_key(), start_at),
            Err(RespondError::BadSignature)
        );

        // At exact expiry boundary -> Expired
        prop_assert_eq!(
            respond(&peer_sk, "node-b", &req, &prober_sk.verifying_key(), req.expires_at),
            Err(RespondError::Expired)
        );

        // Just before expiry -> Ok with exact bindings
        let answer_at = req.expires_at - 1;
        let resp = respond(&peer_sk, "node-b", &req, &prober_sk.verifying_key(), answer_at)
            .expect("valid response");
        prop_assert_eq!(resp.responder.as_str(), "node-b");
        prop_assert_eq!(resp.prober.as_str(), "node-a");
        prop_assert_eq!(resp.scope.as_str(), "scope-main");
        prop_assert_eq!(resp.nonce, nonce);
        prop_assert_eq!(resp.request_digest, req.digest());
        prop_assert_eq!(resp.responded_at, answer_at);
    }

    #[test]
    fn receive_rejects_mismatched_and_forged_responses_without_mutating_state(
        prober_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        start_at in 100_u64..=5_000_u64,
        timeout in 10_u64..=500_u64,
        ttl in 20_u64..=1_000_u64,
    ) {
        let prober_sk = SigningKey::from_bytes(&prober_seed);
        let peer_sk = SigningKey::from_bytes(&peer_seed);
        let mut peers = BTreeMap::new();
        peers.insert("node-b".to_owned(), peer_sk.verifying_key());

        let mut prober = Prober::new(
            "node-a".to_owned(),
            prober_sk.clone(),
            "scope-sec".to_owned(),
            ProbeConfig { interval: 60, jitter: 5, timeout, ttl },
            peers,
            start_at,
        )
        .expect("prober");

        // Unknown peer start -> UnknownPeer
        prop_assert_eq!(prober.start("node-ghost", nonce, start_at), Err(ProbeError::UnknownPeer));

        let req = prober.start("node-b", nonce, start_at).expect("start");
        // Second concurrent start -> InFlight
        prop_assert_eq!(prober.start("node-b", nonce, start_at), Err(ProbeError::InFlight));

        let respond_at = start_at + 2;
        let recv_at = start_at + 4;
        let valid = respond(&peer_sk, "node-b", &req, &prober_sk.verifying_key(), respond_at)
            .expect("respond");

        // Unsolicited responder
        let mut unsolicited = valid.clone();
        unsolicited.responder = "node-c".to_owned();
        prop_assert_eq!(prober.receive(&unsolicited, recv_at), Err(ProbeError::Unsolicited));

        // Wrong prober
        let mut wrong_prober = valid.clone();
        wrong_prober.prober = "node-x".to_owned();
        prop_assert_eq!(prober.receive(&wrong_prober, recv_at), Err(ProbeError::WrongProber));

        // Wrong scope
        let mut wrong_scope = valid.clone();
        wrong_scope.scope = "scope-other".to_owned();
        prop_assert_eq!(prober.receive(&wrong_scope, recv_at), Err(ProbeError::WrongScope));

        // Wrong nonce
        let mut wrong_nonce = valid.clone();
        wrong_nonce.nonce[0] ^= 0xff;
        prop_assert_eq!(prober.receive(&wrong_nonce, recv_at), Err(ProbeError::WrongNonce));

        // Wrong request digest
        let mut wrong_req = valid.clone();
        wrong_req.request_digest[0] ^= 0xff;
        prop_assert_eq!(prober.receive(&wrong_req, recv_at), Err(ProbeError::WrongRequest));

        // Late arrival (>= expires_at)
        prop_assert_eq!(prober.receive(&valid, req.expires_at), Err(ProbeError::Late));

        // BadTime: responded_at > now
        prop_assert_eq!(prober.receive(&valid, respond_at - 1), Err(ProbeError::BadTime));

        // BadTime: responded_at < sent_at
        let mut early_time = valid.clone();
        early_time.responded_at = start_at - 1;
        prop_assert_eq!(prober.receive(&early_time, recv_at), Err(ProbeError::BadTime));

        // BadSignature
        let mut bad_sig = valid.clone();
        bad_sig.signature[0] ^= 0x80;
        prop_assert_eq!(prober.receive(&bad_sig, recv_at), Err(ProbeError::BadSignature));

        // None of the refusals mutated state
        prop_assert!(prober.in_flight("node-b"));
        prop_assert!(prober.evidence("node-b", recv_at).is_none());

        // Valid response now succeeds
        prop_assert_eq!(prober.receive(&valid, recv_at), Ok(()));
        prop_assert!(!prober.in_flight("node-b"));
        let ev = prober.evidence("node-b", recv_at).expect("fresh evidence");
        prop_assert_eq!(ev.status, LinkStatus::Reachable);
        prop_assert_eq!(ev.observed_at, recv_at);
        prop_assert_eq!(ev.expires_at, recv_at + ttl);
        prop_assert!(ev.is_fresh(recv_at + ttl - 1));
        prop_assert!(!ev.is_fresh(recv_at + ttl));
        prop_assert_eq!(ev.remaining_ttl(recv_at), ttl);
    }

    #[test]
    fn expire_marks_unreachable_and_observation_uses_minimum_ttl(
        prober_seed in any::<[u8; 32]>(),
        peer_b_seed in any::<[u8; 32]>(),
        peer_c_seed in any::<[u8; 32]>(),
        nonce_b in any::<[u8; 32]>(),
        nonce_c in any::<[u8; 32]>(),
        timeout in 10_u64..=100_u64,
        ttl in 50_u64..=500_u64,
    ) {
        // Scenario premise: peer-b's evidence must still be fresh at the
        // check instant. It is received at t=103 (expires 103 + ttl) and
        // checked at req_c.expires_at = 100 + timeout; production filters
        // evidence with a strict `now < expires_at`, so the premise holds
        // exactly when 100 + timeout < 103 + ttl, i.e. timeout <= ttl + 2.
        // Outside it, evidence("peer-b", ..) is None by production's rule.
        prop_assume!(timeout <= ttl + 2);
        let prober_sk = SigningKey::from_bytes(&prober_seed);
        let peer_b_sk = SigningKey::from_bytes(&peer_b_seed);
        let peer_c_sk = SigningKey::from_bytes(&peer_c_seed);

        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), peer_b_sk.verifying_key());
        peers.insert("peer-c".to_owned(), peer_c_sk.verifying_key());

        let mut prober = Prober::new(
            "node-a".to_owned(),
            prober_sk.clone(),
            "scope-topo".to_owned(),
            ProbeConfig { interval: 60, jitter: 10, timeout, ttl },
            peers,
            100,
        )
        .expect("prober");

        let req_b = prober.start("peer-b", nonce_b, 100).expect("start b");
        let req_c = prober.start("peer-c", nonce_c, 100).expect("start c");

        // peer-b answers at t=102, received at t=103 -> expires at 103 + ttl
        let resp_b = respond(&peer_b_sk, "peer-b", &req_b, &prober_sk.verifying_key(), 102)
            .expect("respond b");
        prober.receive(&resp_b, 103).expect("receive b");

        // peer-c never answers; expire at req_c.expires_at -> expires at req_c.expires_at + ttl
        let expired_peers = prober.expire(req_c.expires_at);
        prop_assert_eq!(expired_peers, vec!["peer-c".to_owned()]);
        prop_assert!(!prober.in_flight("peer-c"));

        let check_at = req_c.expires_at;
        let ev_b = prober.evidence("peer-b", check_at).expect("ev b");
        let ev_c = prober.evidence("peer-c", check_at).expect("ev c");
        prop_assert_eq!(ev_b.status, LinkStatus::Reachable);
        prop_assert_eq!(ev_c.status, LinkStatus::Unreachable);
        prop_assert_eq!(ev_c.observed_at, req_c.expires_at);

        let obs = prober.observation(check_at).expect("observation");
        prop_assert_eq!(obs.observer.as_str(), "node-a");
        prop_assert_eq!(obs.scope.as_str(), "scope-topo");
        prop_assert_eq!(obs.links.get("peer-b"), Some(&LinkStatus::Reachable));
        prop_assert_eq!(obs.links.get("peer-c"), Some(&LinkStatus::Unreachable));
        prop_assert_eq!(obs.expires_at, ev_b.expires_at.min(ev_c.expires_at));

        // After both expire, observation is None
        let after_all = ev_b.expires_at.max(ev_c.expires_at);
        prop_assert!(prober.observation(after_all).is_none());
        prop_assert_eq!(prober.fresh_evidence_count(after_all), 0);
    }

    #[test]
    fn disable_drops_state_while_preserving_peers_and_enable_resumes(
        prober_seed in any::<[u8; 32]>(),
        peer_b_seed in any::<[u8; 32]>(),
        peer_c_seed in any::<[u8; 32]>(),
        nonce_b in any::<[u8; 32]>(),
        nonce_c in any::<[u8; 32]>(),
        resume_at in 500_u64..=5_000_u64,
    ) {
        let prober_sk = SigningKey::from_bytes(&prober_seed);
        let peer_b_sk = SigningKey::from_bytes(&peer_b_seed);
        let peer_c_sk = SigningKey::from_bytes(&peer_c_seed);

        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), peer_b_sk.verifying_key());
        peers.insert("peer-c".to_owned(), peer_c_sk.verifying_key());

        let mut prober = Prober::new(
            "node-a".to_owned(),
            prober_sk.clone(),
            "scope-rb".to_owned(),
            ProbeConfig { interval: 30, jitter: 5, timeout: 10, ttl: 100 },
            peers,
            100,
        )
        .expect("prober");

        let req_b = prober.start("peer-b", nonce_b, 100).expect("start b");
        let _req_c = prober.start("peer-c", nonce_c, 100).expect("start c");
        let resp_b = respond(&peer_b_sk, "peer-b", &req_b, &prober_sk.verifying_key(), 101)
            .expect("respond b");
        prober.receive(&resp_b, 102).expect("receive b");

        prop_assert_eq!(prober.in_flight_count(), 1);
        prop_assert_eq!(prober.fresh_evidence_count(102), 1);

        // Disable drops in-flight & evidence, refuses new probes, keeps configured peers
        prober.disable();
        prop_assert!(!prober.is_enabled());
        prop_assert_eq!(prober.peer_count(), 2);
        prop_assert_eq!(prober.in_flight_count(), 0);
        prop_assert_eq!(prober.fresh_evidence_count(102), 0);
        prop_assert!(prober.observation(102).is_none());
        prop_assert!(prober.due(102).is_empty());
        prop_assert_eq!(prober.start("peer-b", nonce_b, 102), Err(ProbeError::Disabled));

        // Enable makes all peers due at resume_at and restores probing
        prober.enable(resume_at);
        prop_assert!(prober.is_enabled());
        prop_assert_eq!(prober.due(resume_at), vec!["peer-b".to_owned(), "peer-c".to_owned()]);
        prop_assert!(prober.start("peer-b", nonce_b, resume_at).is_ok());
        prop_assert_eq!(prober.in_flight_count(), 1);
    }
}

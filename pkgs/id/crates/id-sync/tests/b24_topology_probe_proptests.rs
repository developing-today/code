//! Property-based tests for `id_sync::federation::slices::b24_topology_probe`.
//!
//! Covers `Prober` construction validation, signed `ProbeRequest`/`ProbeResponse`
//! round-trips via `respond`, jittered scheduling, response tamper/replay/timing
//! rejections, timeout expiry into `LinkStatus::Unreachable`, TTL-bounded
//! `RouteObservation` projection, and `disable`/`enable` rollback invariants.
//!
//! Refs #10265.

use std::collections::BTreeMap;

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b23_routing_state::LinkStatus;
use id_sync::federation::slices::b24_topology_probe::{
    ConfigError, Nonce, ProbeConfig, ProbeError, Prober, RespondError, respond,
};
use proptest::prelude::*;

fn make_config(interval: u64, jitter: u64, timeout: u64, ttl: u64) -> ProbeConfig {
    ProbeConfig {
        interval,
        jitter,
        timeout,
        ttl,
    }
}

proptest! {
    #[test]
    fn prober_round_trip_evidence_ttl_and_observation_invariants(
        seed_me in any::<[u8; 32]>(),
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        nonce_a in any::<Nonce>(),
        nonce_b in any::<Nonce>(),
        now in 100_u64..=10_000,
        interval in 10_u64..=500,
        jitter in 0_u64..=200,
        timeout in 5_u64..=100,
        ttl in 10_u64..=500,
        resp_delay in 0_u64..=99,
    ) {
        prop_assume!(seed_me != seed_a && seed_me != seed_b && seed_a != seed_b);
        let sk_me = SigningKey::from_bytes(&seed_me);
        let sk_a = SigningKey::from_bytes(&seed_a);
        let sk_b = SigningKey::from_bytes(&seed_b);

        let peers = BTreeMap::from([
            (String::from("peer-a"), sk_a.verifying_key()),
            (String::from("peer-b"), sk_b.verifying_key()),
        ]);
        let cfg = make_config(interval, jitter, timeout, ttl);
        let Ok(mut prober) = Prober::new(
            String::from("node-me"),
            sk_me.clone(),
            String::from("scope/main"),
            cfg,
            peers,
            now,
        ) else {
            return Err(TestCaseError::fail("Prober::new failed on valid config"));
        };

        prop_assert!(prober.is_enabled());
        prop_assert_eq!(prober.peer_count(), 2);
        prop_assert_eq!(prober.in_flight_count(), 0);
        prop_assert_eq!(prober.fresh_evidence_count(now), 0);
        prop_assert!(prober.observation(now).is_none());
        prop_assert_eq!(prober.due(now), vec![String::from("peer-a"), String::from("peer-b")]);

        // Start probe to peer-a; duplicate start while in flight is rejected.
        let Ok(req_a) = prober.start("peer-a", nonce_a, now) else {
            return Err(TestCaseError::fail("start peer-a failed"));
        };
        prop_assert!(prober.in_flight("peer-a"));
        prop_assert_eq!(prober.in_flight_count(), 1);
        prop_assert_eq!(prober.start("peer-a", nonce_b, now), Err(ProbeError::InFlight));

        // Responder answers before timeout.
        let t_resp = now.saturating_add(resp_delay % timeout);
        let Ok(resp_a) = respond(&sk_a, "peer-a", &req_a, &sk_me.verifying_key(), t_resp) else {
            return Err(TestCaseError::fail("respond failed for valid request"));
        };
        prop_assert_eq!(resp_a.request_digest, req_a.digest());
        prop_assert_eq!(prober.receive(&resp_a, t_resp), Ok(()));
        prop_assert!(!prober.in_flight("peer-a"));
        prop_assert_eq!(prober.in_flight_count(), 0);

        // Evidence is Reachable and fresh across [t_resp, t_resp + ttl).
        let Some(ev_a) = prober.evidence("peer-a", t_resp) else {
            return Err(TestCaseError::fail("expected fresh evidence for peer-a"));
        };
        prop_assert_eq!(ev_a.status, LinkStatus::Reachable);
        prop_assert_eq!(ev_a.observed_at, t_resp);
        prop_assert_eq!(ev_a.expires_at, t_resp.saturating_add(ttl));
        prop_assert!(ev_a.is_fresh(t_resp));
        prop_assert_eq!(ev_a.remaining_ttl(t_resp), ttl);
        prop_assert!(!ev_a.is_fresh(ev_a.expires_at));
        prop_assert_eq!(ev_a.remaining_ttl(ev_a.expires_at), 0);
        prop_assert!(prober.evidence("peer-a", ev_a.expires_at).is_none());

        // Start probe to peer-b and let it expire -> LinkStatus::Unreachable.
        let Ok(req_b) = prober.start("peer-b", nonce_b, now) else {
            return Err(TestCaseError::fail("start peer-b failed"));
        };
        let t_exp = req_b.expires_at;
        prop_assert_eq!(prober.expire(t_exp.saturating_sub(1)), Vec::<String>::new());
        prop_assert_eq!(prober.expire(t_exp), vec![String::from("peer-b")]);
        prop_assert!(!prober.in_flight("peer-b"));

        let Some(ev_b) = prober.evidence("peer-b", t_exp) else {
            return Err(TestCaseError::fail("expected unreachable evidence for peer-b"));
        };
        prop_assert_eq!(ev_b.status, LinkStatus::Unreachable);
        prop_assert_eq!(ev_b.observed_at, t_exp);

        // Observation carries only fresh links and uses the minimum expiry.
        if let Some(obs) = prober.observation(t_exp) {
            prop_assert_eq!(obs.observer, "node-me");
            prop_assert_eq!(obs.scope, "scope/main");
            prop_assert_eq!(obs.observed_at, t_exp);
            prop_assert_eq!(obs.links.get("peer-b").copied(), Some(LinkStatus::Unreachable));
            if ev_a.is_fresh(t_exp) {
                prop_assert_eq!(obs.links.get("peer-a").copied(), Some(LinkStatus::Reachable));
                prop_assert_eq!(obs.expires_at, ev_a.expires_at.min(ev_b.expires_at));
            } else {
                prop_assert!(!obs.links.contains_key("peer-a"));
                prop_assert_eq!(obs.expires_at, ev_b.expires_at);
            }
        } else {
            return Err(TestCaseError::fail("expected observation at t_exp"));
        }

        // Disable drops all in-flight and evidence while preserving configured peers.
        prober.disable();
        prop_assert!(!prober.is_enabled());
        prop_assert_eq!(prober.peer_count(), 2);
        prop_assert_eq!(prober.fresh_evidence_count(t_exp), 0);
        prop_assert!(prober.due(t_exp).is_empty());
        prop_assert!(prober.observation(t_exp).is_none());
        prop_assert_eq!(prober.start("peer-a", nonce_a, t_exp), Err(ProbeError::Disabled));

        // Re-enable makes all configured peers due immediately at resume time.
        let t_resume = t_exp.saturating_add(5);
        prober.enable(t_resume);
        prop_assert!(prober.is_enabled());
        prop_assert_eq!(prober.due(t_resume), vec![String::from("peer-a"), String::from("peer-b")]);
    }

    #[test]
    fn prober_config_respond_and_receive_error_paths(
        seed_me in any::<[u8; 32]>(),
        seed_a in any::<[u8; 32]>(),
        nonce in any::<Nonce>(),
        now in 100_u64..=5_000,
    ) {
        prop_assume!(seed_me != seed_a);
        let sk_me = SigningKey::from_bytes(&seed_me);
        let sk_a = SigningKey::from_bytes(&seed_a);

        // ConfigError::SelfProbe and ConfigError::ZeroDuration.
        let self_peers = BTreeMap::from([(String::from("node-me"), sk_me.verifying_key())]);
        prop_assert_eq!(
            Prober::new(
                String::from("node-me"),
                sk_me.clone(),
                String::from("s"),
                make_config(10, 5, 10, 20),
                self_peers,
                now,
            ).err(),
            Some(ConfigError::SelfProbe)
        );
        let peers = BTreeMap::from([(String::from("peer-a"), sk_a.verifying_key())]);
        prop_assert_eq!(
            Prober::new(
                String::from("node-me"),
                sk_me.clone(),
                String::from("s"),
                make_config(10, 5, 0, 20),
                peers.clone(),
                now,
            ).err(),
            Some(ConfigError::ZeroDuration)
        );
        prop_assert_eq!(
            Prober::new(
                String::from("node-me"),
                sk_me.clone(),
                String::from("s"),
                make_config(10, 5, 10, 0),
                peers.clone(),
                now,
            ).err(),
            Some(ConfigError::ZeroDuration)
        );

        let Ok(mut prober) = Prober::new(
            String::from("node-me"),
            sk_me.clone(),
            String::from("scope/a"),
            make_config(60, 10, 20, 100),
            peers,
            now,
        ) else {
            return Err(TestCaseError::fail("Prober::new failed"));
        };

        // UnknownPeer.
        prop_assert_eq!(prober.start("unknown", nonce, now), Err(ProbeError::UnknownPeer));

        let Ok(req) = prober.start("peer-a", nonce, now) else {
            return Err(TestCaseError::fail("start failed"));
        };

        // RespondError::NotForMe, Expired, BadSignature.
        prop_assert_eq!(
            respond(&sk_a, "wrong-target", &req, &sk_me.verifying_key(), now),
            Err(RespondError::NotForMe)
        );
        prop_assert_eq!(
            respond(&sk_a, "peer-a", &req, &sk_me.verifying_key(), req.expires_at),
            Err(RespondError::Expired)
        );
        let mut bad_req = req.clone();
        bad_req.signature[0] ^= 0xFF;
        prop_assert_eq!(
            respond(&sk_a, "peer-a", &bad_req, &sk_me.verifying_key(), now),
            Err(RespondError::BadSignature)
        );

        // Valid response mutated along each checked field must be refused without clearing in_flight.
        let t_ok = now.saturating_add(5);
        let Ok(valid_resp) = respond(&sk_a, "peer-a", &req, &sk_me.verifying_key(), t_ok) else {
            return Err(TestCaseError::fail("respond failed"));
        };

        let mut unsolicited = valid_resp.clone();
        unsolicited.responder = String::from("other-peer");
        prop_assert_eq!(prober.receive(&unsolicited, t_ok), Err(ProbeError::Unsolicited));

        let mut wrong_prober = valid_resp.clone();
        wrong_prober.prober = String::from("other-prober");
        prop_assert_eq!(prober.receive(&wrong_prober, t_ok), Err(ProbeError::WrongProber));

        let mut wrong_scope = valid_resp.clone();
        wrong_scope.scope = String::from("scope/other");
        prop_assert_eq!(prober.receive(&wrong_scope, t_ok), Err(ProbeError::WrongScope));

        let mut wrong_nonce = valid_resp.clone();
        wrong_nonce.nonce[0] ^= 0x01;
        prop_assert_eq!(prober.receive(&wrong_nonce, t_ok), Err(ProbeError::WrongNonce));

        let mut wrong_req = valid_resp.clone();
        wrong_req.request_digest[0] ^= 0x01;
        prop_assert_eq!(prober.receive(&wrong_req, t_ok), Err(ProbeError::WrongRequest));

        // Late at request.expires_at.
        prop_assert_eq!(prober.receive(&valid_resp, req.expires_at), Err(ProbeError::Late));

        // BadTime: responded_at > now and responded_at < sent_at.
        prop_assert_eq!(prober.receive(&valid_resp, t_ok.saturating_sub(1)), Err(ProbeError::BadTime));
        let mut early_resp = valid_resp.clone();
        early_resp.responded_at = now.saturating_sub(1);
        early_resp.signature = sk_a.sign(&early_resp.preimage()).to_bytes();
        prop_assert_eq!(prober.receive(&early_resp, t_ok), Err(ProbeError::BadTime));

        // BadSignature.
        let mut bad_sig = valid_resp;
        bad_sig.signature[0] ^= 0xAA;
        prop_assert_eq!(prober.receive(&bad_sig, t_ok), Err(ProbeError::BadSignature));

        // Probe remains in flight after all refusals.
        prop_assert!(prober.in_flight("peer-a"));
        prop_assert_eq!(prober.fresh_evidence_count(t_ok), 0);

        // Label checks.
        prop_assert_eq!(ConfigError::SelfProbe.as_str(), "self_probe");
        prop_assert_eq!(ConfigError::ZeroDuration.as_str(), "zero_duration");
        prop_assert_eq!(RespondError::NotForMe.as_str(), "not_for_me");
        prop_assert_eq!(ProbeError::BadSignature.as_str(), "bad_signature");
    }
}

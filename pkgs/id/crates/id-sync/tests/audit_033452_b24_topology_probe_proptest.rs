//! Property-based tests for `id_sync::federation::slices::b24_topology_probe`
//! (Run 191, seed `5a3bb906fdcfbaaf`).
//!
//! Refs #10265.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b23_routing_state::LinkStatus;
use id_sync::federation::slices::b24_topology_probe::{
    ConfigError, Evidence, Nonce, ProbeConfig, ProbeError, Prober, RespondError, respond,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_prober_config_validation_rejects_self_probe_and_zero_durations(
        key_seed in any::<[u8; 32]>(),
        interval in 0u64..=1_000,
        jitter in 0u64..=1_000,
        positive in 1u64..=1_000,
        now in 0u64..=10_000,
    ) {
        let key = SigningKey::from_bytes(&key_seed);

        let mut self_peers = BTreeMap::new();
        self_peers.insert("node-a".to_owned(), key.verifying_key());
        let valid_cfg = ProbeConfig {
            interval,
            jitter,
            timeout: positive,
            ttl: positive,
        };
        prop_assert_eq!(
            Prober::new("node-a".to_owned(), key.clone(), "s".to_owned(), valid_cfg, self_peers, now).unwrap_err(),
            ConfigError::SelfProbe
        );

        let zero_timeout = ProbeConfig { interval, jitter, timeout: 0, ttl: positive };
        prop_assert_eq!(
            Prober::new("node-a".to_owned(), key.clone(), "s".to_owned(), zero_timeout, BTreeMap::new(), now).unwrap_err(),
            ConfigError::ZeroDuration
        );

        let zero_ttl = ProbeConfig { interval, jitter, timeout: positive, ttl: 0 };
        prop_assert_eq!(
            Prober::new("node-a".to_owned(), key, "s".to_owned(), zero_ttl, BTreeMap::new(), now).unwrap_err(),
            ConfigError::ZeroDuration
        );
    }

    #[test]
    fn prop_probe_round_trip_marks_reachable_and_builds_scoped_observation(
        prober_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<Nonce>(),
        t0 in 100u64..=100_000,
        timeout in 5u64..=500,
        ttl in 10u64..=5_000,
        resp_offset in 0u64..=4,
    ) {
        let prober_key = SigningKey::from_bytes(&prober_seed);
        let peer_key = SigningKey::from_bytes(&peer_seed);
        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), peer_key.verifying_key());
        let cfg = ProbeConfig { interval: 30, jitter: 10, timeout, ttl };

        let mut prober = Prober::new(
            "peer-a".to_owned(),
            prober_key.clone(),
            "scope-x".to_owned(),
            cfg,
            peers,
            t0,
        )
        .unwrap();

        prop_assert_eq!(prober.due(t0), vec!["peer-b".to_owned()]);
        let req = prober.start("peer-b", nonce, t0).unwrap();
        prop_assert!(prober.in_flight("peer-b"));
        prop_assert_eq!(prober.start("peer-b", nonce, t0), Err(ProbeError::InFlight));
        prop_assert_eq!(prober.start("unknown", nonce, t0), Err(ProbeError::UnknownPeer));

        let resp_t = t0 + resp_offset;
        let resp = respond(&peer_key, "peer-b", &req, &prober_key.verifying_key(), resp_t).unwrap();
        prop_assert_eq!(resp.request_digest, req.digest());
        prop_assert_eq!(prober.receive(&resp, resp_t), Ok(()));
        prop_assert!(!prober.in_flight("peer-b"));

        let ev = prober.evidence("peer-b", resp_t).unwrap();
        prop_assert_eq!(ev.status, LinkStatus::Reachable);
        prop_assert_eq!(ev.observed_at, resp_t);
        prop_assert_eq!(ev.expires_at, resp_t + ttl);
        prop_assert_eq!(prober.evidence("peer-b", resp_t + ttl), None);

        let obs = prober.observation(resp_t).unwrap();
        prop_assert_eq!(obs.observer.as_str(), "peer-a");
        prop_assert_eq!(obs.scope.as_str(), "scope-x");
        prop_assert_eq!(obs.expires_at, resp_t + ttl);
        prop_assert_eq!(obs.links.get("peer-b").copied(), Some(LinkStatus::Reachable));
        prop_assert!(prober.observation(resp_t + ttl).is_none());
    }

    #[test]
    fn prop_respond_rejects_wrong_target_tampered_sig_and_expired_request(
        prober_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        nonce in any::<Nonce>(),
        t0 in 100u64..=10_000,
        timeout in 1u64..=500,
    ) {
        prop_assume!(prober_seed != other_seed);
        let prober_key = SigningKey::from_bytes(&prober_seed);
        let peer_key = SigningKey::from_bytes(&peer_seed);
        let other_key = SigningKey::from_bytes(&other_seed);

        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), peer_key.verifying_key());
        let cfg = ProbeConfig { interval: 20, jitter: 5, timeout, ttl: 60 };
        let mut prober = Prober::new("peer-a".to_owned(), prober_key.clone(), "s".to_owned(), cfg, peers, t0).unwrap();
        let req = prober.start("peer-b", nonce, t0).unwrap();

        prop_assert_eq!(
            respond(&peer_key, "peer-c", &req, &prober_key.verifying_key(), t0),
            Err(RespondError::NotForMe)
        );
        prop_assert_eq!(
            respond(&peer_key, "peer-b", &req, &other_key.verifying_key(), t0),
            Err(RespondError::BadSignature)
        );
        prop_assert_eq!(
            respond(&peer_key, "peer-b", &req, &prober_key.verifying_key(), t0 + timeout),
            Err(RespondError::Expired)
        );
    }

    #[test]
    fn prop_receive_refuses_tampered_fields_and_leaves_in_flight_unchanged(
        prober_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<Nonce>(),
        t0 in 100u64..=10_000,
        timeout in 5u64..=500,
    ) {
        let prober_key = SigningKey::from_bytes(&prober_seed);
        let peer_key = SigningKey::from_bytes(&peer_seed);
        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), peer_key.verifying_key());
        let cfg = ProbeConfig { interval: 20, jitter: 5, timeout, ttl: 60 };
        let mut prober = Prober::new("peer-a".to_owned(), prober_key.clone(), "s".to_owned(), cfg, peers, t0).unwrap();
        let req = prober.start("peer-b", nonce, t0).unwrap();
        let good = respond(&peer_key, "peer-b", &req, &prober_key.verifying_key(), t0 + 1).unwrap();

        let mut unsolicited = good.clone();
        unsolicited.responder = "stranger".to_owned();
        prop_assert_eq!(prober.receive(&unsolicited, t0 + 2), Err(ProbeError::Unsolicited));

        let mut wrong_prober = good.clone();
        wrong_prober.prober = "other-prober".to_owned();
        prop_assert_eq!(prober.receive(&wrong_prober, t0 + 2), Err(ProbeError::WrongProber));

        let mut wrong_scope = good.clone();
        wrong_scope.scope = "other-scope".to_owned();
        prop_assert_eq!(prober.receive(&wrong_scope, t0 + 2), Err(ProbeError::WrongScope));

        let mut wrong_nonce = good.clone();
        wrong_nonce.nonce[0] ^= 0xff;
        prop_assert_eq!(prober.receive(&wrong_nonce, t0 + 2), Err(ProbeError::WrongNonce));

        let mut wrong_req = good.clone();
        wrong_req.request_digest[0] ^= 0xff;
        prop_assert_eq!(prober.receive(&wrong_req, t0 + 2), Err(ProbeError::WrongRequest));

        prop_assert_eq!(prober.receive(&good, t0 + timeout), Err(ProbeError::Late));
        prop_assert_eq!(prober.receive(&good, t0), Err(ProbeError::BadTime));

        let mut bad_sig = good.clone();
        bad_sig.signature[0] ^= 0x01;
        prop_assert_eq!(prober.receive(&bad_sig, t0 + 2), Err(ProbeError::BadSignature));

        // Even re-signed with wrong prober/time still rejected; probe stays in flight with no evidence.
        let mut future_resp = good;
        future_resp.responded_at = t0 + 3;
        future_resp.signature = peer_key.sign(&future_resp.preimage()).to_bytes();
        prop_assert_eq!(prober.receive(&future_resp, t0 + 2), Err(ProbeError::BadTime));

        prop_assert!(prober.in_flight("peer-b"));
        prop_assert_eq!(prober.fresh_evidence_count(t0 + 2), 0);
    }

    #[test]
    fn prop_expire_marks_timed_out_probes_unreachable_and_observation_min_expires_at(
        prober_seed in any::<[u8; 32]>(),
        key_a_seed in any::<[u8; 32]>(),
        key_b_seed in any::<[u8; 32]>(),
        nonce_a in any::<Nonce>(),
        nonce_b in any::<Nonce>(),
        t0 in 100u64..=10_000,
        timeout in 5u64..=100,
        ttl in 50u64..=500,
    ) {
        // Scenario premise: the reachable peer's evidence must still be
        // live at the observation instant t0+timeout. Production filters
        // evidence with a strict `now < expires_at` (b24_topology_probe.rs
        // :476/:485) and peer-a's evidence expires at t0+1+ttl, so the
        // premise holds exactly when timeout <= ttl; outside it the
        // evidence() unwrap below is None by production's own rule.
        prop_assume!(timeout <= ttl);
        let prober_key = SigningKey::from_bytes(&prober_seed);
        let key_a = SigningKey::from_bytes(&key_a_seed);
        let key_b = SigningKey::from_bytes(&key_b_seed);
        let mut peers = BTreeMap::new();
        peers.insert("peer-a".to_owned(), key_a.verifying_key());
        peers.insert("peer-b".to_owned(), key_b.verifying_key());
        let cfg = ProbeConfig { interval: 30, jitter: 5, timeout, ttl };
        let mut prober = Prober::new("me".to_owned(), prober_key.clone(), "s".to_owned(), cfg, peers, t0).unwrap();

        let req_a = prober.start("peer-a", nonce_a, t0).unwrap();
        let _req_b = prober.start("peer-b", nonce_b, t0).unwrap();

        let resp_a = respond(&key_a, "peer-a", &req_a, &prober_key.verifying_key(), t0 + 1).unwrap();
        prober.receive(&resp_a, t0 + 1).unwrap();

        let expired = prober.expire(t0 + timeout);
        prop_assert_eq!(expired, vec!["peer-b".to_owned()]);
        prop_assert!(!prober.in_flight("peer-b"));

        let ev_a = prober.evidence("peer-a", t0 + timeout).unwrap();
        let ev_b = prober.evidence("peer-b", t0 + timeout).unwrap();
        prop_assert_eq!(ev_a.status, LinkStatus::Reachable);
        prop_assert_eq!(ev_b.status, LinkStatus::Unreachable);
        prop_assert_eq!(ev_b.observed_at, t0 + timeout);

        let obs = prober.observation(t0 + timeout).unwrap();
        prop_assert_eq!(obs.expires_at, ev_a.expires_at.min(ev_b.expires_at));
        prop_assert_eq!(obs.links.len(), 2);
    }

    #[test]
    fn prop_disable_drops_state_and_enable_reschedules_all_peers(
        prober_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<Nonce>(),
        t0 in 100u64..=10_000,
    ) {
        let prober_key = SigningKey::from_bytes(&prober_seed);
        let peer_key = SigningKey::from_bytes(&peer_seed);
        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), peer_key.verifying_key());
        let cfg = ProbeConfig { interval: 50, jitter: 10, timeout: 10, ttl: 100 };
        let mut prober = Prober::new("peer-a".to_owned(), prober_key, "s".to_owned(), cfg, peers, t0).unwrap();

        let _ = prober.start("peer-b", nonce, t0).unwrap();
        prober.disable();
        prop_assert!(!prober.is_enabled());
        prop_assert_eq!(prober.in_flight_count(), 0);
        prop_assert_eq!(prober.fresh_evidence_count(t0), 0);
        prop_assert!(prober.due(t0 + 1_000).is_empty());
        prop_assert_eq!(prober.start("peer-b", nonce, t0 + 1), Err(ProbeError::Disabled));
        prop_assert_eq!(prober.peer_count(), 1);

        prober.enable(t0 + 200);
        prop_assert!(prober.is_enabled());
        prop_assert_eq!(prober.due(t0 + 200), vec!["peer-b".to_owned()]);
    }

    #[test]
    fn prop_jitter_from_nonce_stays_within_interval_plus_jitter_bound(
        prober_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<Nonce>(),
        interval in 1u64..=1_000,
        jitter in 0u64..=1_000,
        t0 in 100u64..=10_000,
    ) {
        let prober_key = SigningKey::from_bytes(&prober_seed);
        let peer_key = SigningKey::from_bytes(&peer_seed);
        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), peer_key.verifying_key());
        let cfg = ProbeConfig { interval, jitter, timeout: 10, ttl: 100 };
        let mut prober = Prober::new("peer-a".to_owned(), prober_key.clone(), "s".to_owned(), cfg, peers, t0).unwrap();

        let req = prober.start("peer-b", nonce, t0).unwrap();
        let resp = respond(&peer_key, "peer-b", &req, &prober_key.verifying_key(), t0).unwrap();
        prober.receive(&resp, t0).unwrap();

        prop_assert!(prober.due(t0 + interval - 1).is_empty());
        prop_assert_eq!(prober.due(t0 + interval + jitter), vec!["peer-b".to_owned()]);
    }

    #[test]
    fn prop_evidence_freshness_and_remaining_ttl_monotonic(
        observed_at in 0u64..=100_000,
        ttl in 1u64..=10_000,
        now in 0u64..=120_000,
    ) {
        let ev = Evidence {
            status: LinkStatus::Reachable,
            observed_at,
            expires_at: observed_at + ttl,
        };
        prop_assert_eq!(ev.is_fresh(now), now < ev.expires_at);
        prop_assert_eq!(ev.remaining_ttl(now), ev.expires_at.saturating_sub(now));
    }
}

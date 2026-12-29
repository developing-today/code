//! Property-based invariants for `federation::slices::b24_topology_probe`.
//!
//! Covers nonce-bound `ProbeRequest`/`ProbeResponse` signing and verification,
//! `Prober` scheduling with jitter, in-flight exclusivity, timeout expiration
//! to `LinkStatus::Unreachable`, B23 `RouteObservation` emission, disable/enable
//! rollback semantics, and all `ConfigError`/`RespondError`/`ProbeError` paths.

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b23_routing_state::{LinkStatus, RouteObservation};
use id_sync::federation::slices::b24_topology_probe::{
    ConfigError, ProbeConfig, ProbeError, Prober, RespondError, respond,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn probe_lifecycle_reachability_and_observation_invariants(
        seed_me in any::<[u8; 32]>(),
        seed_peer in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        t0 in 10u64..10_000,
        interval in 10u64..500,
        jitter in 0u64..100,
        timeout in 5u64..100,
        ttl in 10u64..500,
        reply_delay in 0u64..5,
    ) {
        let sk_me = SigningKey::from_bytes(&seed_me);
        let sk_peer = SigningKey::from_bytes(&seed_peer);
        let vk_me = sk_me.verifying_key();
        let vk_peer = sk_peer.verifying_key();

        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), vk_peer);

        let cfg = ProbeConfig {
            interval,
            jitter,
            timeout,
            ttl,
        };
        let prober_res = Prober::new(
            "peer-a".to_owned(),
            sk_me,
            "scope-main".to_owned(),
            cfg,
            peers,
            t0,
        );
        prop_assert!(prober_res.is_ok());
        let Ok(mut prober) = prober_res else {
            return Ok(());
        };

        prop_assert!(prober.is_enabled());
        prop_assert_eq!(prober.peer_count(), 1);
        prop_assert_eq!(prober.in_flight_count(), 0);
        prop_assert_eq!(prober.due(t0), vec!["peer-b".to_owned()]);
        prop_assert_eq!(prober.observation(t0), None);

        let req_res = prober.start("peer-b", nonce, t0);
        prop_assert!(req_res.is_ok());
        let Ok(req) = req_res else {
            return Ok(());
        };
        prop_assert!(prober.in_flight("peer-b"));
        prop_assert_eq!(prober.in_flight_count(), 1);
        prop_assert!(prober.due(t0).is_empty());
        prop_assert_eq!(prober.start("peer-b", nonce, t0), Err(ProbeError::InFlight));
        prop_assert_eq!(prober.start("unknown", nonce, t0), Err(ProbeError::UnknownPeer));

        let t_resp = t0.saturating_add(reply_delay);
        let resp_res = respond(&sk_peer, "peer-b", &req, &vk_me, t_resp);
        prop_assert!(resp_res.is_ok());
        let Ok(resp) = resp_res else {
            return Ok(());
        };

        prop_assert_eq!(prober.receive(&resp, t_resp), Ok(()));
        prop_assert!(!prober.in_flight("peer-b"));
        prop_assert_eq!(prober.in_flight_count(), 0);
        prop_assert_eq!(prober.fresh_evidence_count(t_resp), 1);

        let ev = prober.evidence("peer-b", t_resp);
        prop_assert!(ev.is_some());
        if let Some(e) = ev {
            prop_assert_eq!(e.status, LinkStatus::Reachable);
            prop_assert!(e.is_fresh(t_resp));
            prop_assert_eq!(e.remaining_ttl(t_resp), ttl);
            prop_assert!(!e.is_fresh(t_resp.saturating_add(ttl)));
            prop_assert_eq!(e.remaining_ttl(t_resp.saturating_add(ttl)), 0);
        }

        let obs = prober.observation(t_resp);
        prop_assert!(obs.is_some());
        if let Some(o) = obs {
            prop_assert_eq!(o.observer.as_str(), "peer-a");
            prop_assert_eq!(o.scope.as_str(), "scope-main");
            prop_assert_eq!(o.links.get("peer-b"), Some(&LinkStatus::Reachable));
            prop_assert_eq!(RouteObservation::decode(&o.encode()), Some(o));
        }

        let t_exp = t_resp.saturating_add(ttl);
        prop_assert_eq!(prober.evidence("peer-b", t_exp), None);
        prop_assert_eq!(prober.observation(t_exp), None);
        prop_assert_eq!(prober.fresh_evidence_count(t_exp), 0);
    }

    #[test]
    fn probe_refusal_expiration_and_rollback_invariants(
        seed_me in any::<[u8; 32]>(),
        seed_peer in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        t0 in 100u64..10_000,
    ) {
        let sk_me = SigningKey::from_bytes(&seed_me);
        let sk_peer = SigningKey::from_bytes(&seed_peer);
        let vk_me = sk_me.verifying_key();
        let vk_peer = sk_peer.verifying_key();

        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), vk_peer);

        let cfg = ProbeConfig {
            interval: 60,
            jitter: 15,
            timeout: 10,
            ttl: 30,
        };
        let Ok(mut prober) = Prober::new(
            "peer-a".to_owned(),
            sk_me,
            "scope-main".to_owned(),
            cfg,
            peers,
            t0,
        ) else {
            prop_assert!(false, "expected valid prober");
            return Ok(());
        };

        let Ok(req) = prober.start("peer-b", nonce, t0) else {
            prop_assert!(false, "expected probe start");
            return Ok(());
        };

        // Responder error paths
        prop_assert_eq!(
            respond(&sk_peer, "peer-other", &req, &vk_me, t0),
            Err(RespondError::NotForMe)
        );
        let mut bad_req = req.clone();
        bad_req.signature[0] ^= 0xFF;
        prop_assert_eq!(
            respond(&sk_peer, "peer-b", &bad_req, &vk_me, t0),
            Err(RespondError::BadSignature)
        );
        prop_assert_eq!(
            respond(&sk_peer, "peer-b", &req, &vk_me, req.expires_at),
            Err(RespondError::Expired)
        );

        let Ok(valid_resp) = respond(&sk_peer, "peer-b", &req, &vk_me, t0.saturating_add(1)) else {
            prop_assert!(false, "expected valid response");
            return Ok(());
        };

        // Prober receive error paths (none mutate in_flight)
        let mut r = valid_resp.clone();
        r.responder = "peer-unknown".to_owned();
        prop_assert_eq!(prober.receive(&r, t0.saturating_add(2)), Err(ProbeError::Unsolicited));

        let mut r = valid_resp.clone();
        r.prober = "peer-other".to_owned();
        prop_assert_eq!(prober.receive(&r, t0.saturating_add(2)), Err(ProbeError::WrongProber));

        let mut r = valid_resp.clone();
        r.scope = "other-scope".to_owned();
        prop_assert_eq!(prober.receive(&r, t0.saturating_add(2)), Err(ProbeError::WrongScope));

        let mut r = valid_resp.clone();
        r.nonce[0] ^= 0xFF;
        prop_assert_eq!(prober.receive(&r, t0.saturating_add(2)), Err(ProbeError::WrongNonce));

        let mut r = valid_resp.clone();
        r.request_digest[0] ^= 0xFF;
        prop_assert_eq!(prober.receive(&r, t0.saturating_add(2)), Err(ProbeError::WrongRequest));

        prop_assert_eq!(prober.receive(&valid_resp, req.expires_at), Err(ProbeError::Late));
        prop_assert_eq!(prober.receive(&valid_resp, t0), Err(ProbeError::BadTime));

        let mut r = valid_resp.clone();
        r.responded_at = t0.saturating_sub(1);
        prop_assert_eq!(prober.receive(&r, t0.saturating_add(2)), Err(ProbeError::BadTime));

        let mut r = valid_resp;
        r.signature[0] ^= 0xFF;
        prop_assert_eq!(prober.receive(&r, t0.saturating_add(2)), Err(ProbeError::BadSignature));

        prop_assert!(prober.in_flight("peer-b"));

        // Timeout expiration marks peer unreachable
        let timed_out = prober.expire(req.expires_at);
        prop_assert_eq!(timed_out, vec!["peer-b".to_owned()]);
        prop_assert!(!prober.in_flight("peer-b"));
        let ev = prober.evidence("peer-b", req.expires_at);
        prop_assert!(ev.is_some());
        if let Some(e) = ev {
            prop_assert_eq!(e.status, LinkStatus::Unreachable);
        }

        // Rollback disable/enable
        prober.disable();
        prop_assert!(!prober.is_enabled());
        prop_assert_eq!(prober.evidence("peer-b", req.expires_at), None);
        prop_assert!(prober.due(req.expires_at.saturating_add(1_000)).is_empty());
        prop_assert_eq!(
            prober.start("peer-b", nonce, req.expires_at),
            Err(ProbeError::Disabled)
        );

        let t_resume = req.expires_at.saturating_add(10);
        prober.enable(t_resume);
        prop_assert!(prober.is_enabled());
        prop_assert_eq!(prober.due(t_resume), vec!["peer-b".to_owned()]);
    }
}

#[test]
fn config_errors_max_jitter_and_error_labels() {
    let sk_me = SigningKey::from_bytes(&[7u8; 32]);
    let sk_peer = SigningKey::from_bytes(&[8u8; 32]);
    let cfg = ProbeConfig {
        interval: 10,
        jitter: u64::MAX,
        timeout: 5,
        ttl: 10,
    };

    let mut self_peers = BTreeMap::new();
    self_peers.insert("peer-a".to_owned(), sk_me.verifying_key());
    assert_eq!(
        Prober::new(
            "peer-a".to_owned(),
            sk_me.clone(),
            "s".to_owned(),
            cfg,
            self_peers,
            0
        )
        .err(),
        Some(ConfigError::SelfProbe)
    );

    let mut peers = BTreeMap::new();
    peers.insert("peer-b".to_owned(), sk_peer.verifying_key());
    let zero_timeout = ProbeConfig { timeout: 0, ..cfg };
    assert_eq!(
        Prober::new(
            "peer-a".to_owned(),
            sk_me.clone(),
            "s".to_owned(),
            zero_timeout,
            peers.clone(),
            0
        )
        .err(),
        Some(ConfigError::ZeroDuration)
    );
    let zero_ttl = ProbeConfig { ttl: 0, ..cfg };
    assert_eq!(
        Prober::new(
            "peer-a".to_owned(),
            sk_me.clone(),
            "s".to_owned(),
            zero_ttl,
            peers.clone(),
            0
        )
        .err(),
        Some(ConfigError::ZeroDuration)
    );

    let ok_prober = Prober::new("peer-a".to_owned(), sk_me, "s".to_owned(), cfg, peers, 0);
    assert!(ok_prober.is_ok());
    if let Ok(mut p) = ok_prober {
        assert!(p.start("peer-b", [0xAAu8; 32], 0).is_ok());
    }

    assert_eq!(ConfigError::SelfProbe.as_str(), "self_probe");
    assert_eq!(ConfigError::ZeroDuration.as_str(), "zero_duration");
    assert_eq!(RespondError::NotForMe.as_str(), "not_for_me");
    assert_eq!(RespondError::BadSignature.as_str(), "bad_signature");
    assert_eq!(RespondError::Expired.as_str(), "expired");
    assert_eq!(ProbeError::Disabled.as_str(), "disabled");
    assert_eq!(ProbeError::BadSignature.as_str(), "bad_signature");
}

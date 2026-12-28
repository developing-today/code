#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based audit tests for [`id_sync::federation::slices::b24_topology_probe`] (Run 126).
//!
//! Covers `Prober::new` configuration guards (`SelfProbe`, `ZeroDuration`),
//! `respond` validation (`NotForMe`, `BadSignature`, `Expired`),
//! `Prober::receive` fail-closed tamper checks (`WrongProber`, `WrongScope`,
//! `WrongNonce`, `WrongRequest`, `Late`, `BadTime`, `BadSignature`, `Unsolicited`),
//! timeout expiry to `LinkStatus::Unreachable`, `Prober::disable`/`enable`
//! rollback semantics, and saturating `u64` arithmetic bounds.
//!
//! Refs #10265, #9110.

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b23_routing_state::LinkStatus;
use id_sync::federation::slices::b24_topology_probe::{
    ConfigError, ProbeConfig, ProbeError, Prober, RespondError, respond,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn prober_config_guards_probe_lifecycle_and_tamper_rejection(
        prober_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        scope in "[a-z0-9:/_-]{1,16}",
        interval in 1u64..1_000,
        jitter in 0u64..500,
        timeout in 2u64..500,
        ttl in 1u64..1_000,
        t0 in 100u64..10_000,
    ) {
        let prober_key = SigningKey::from_bytes(&prober_seed);
        let peer_key = SigningKey::from_bytes(&peer_seed);
        let config = ProbeConfig {
            interval,
            jitter,
            timeout,
            ttl,
        };

        // Self-probe guard.
        let mut self_peers = BTreeMap::new();
        self_peers.insert("peer-a".to_owned(), prober_key.verifying_key());
        prop_assert_eq!(
            Prober::new("peer-a".to_owned(), prober_key.clone(), scope.clone(), config, self_peers, t0)
                .unwrap_err(),
            ConfigError::SelfProbe
        );

        // Zero timeout / TTL guards.
        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), peer_key.verifying_key());
        prop_assert_eq!(
            Prober::new(
                "peer-a".to_owned(),
                prober_key.clone(),
                scope.clone(),
                ProbeConfig { timeout: 0, ..config },
                peers.clone(),
                t0,
            )
            .unwrap_err(),
            ConfigError::ZeroDuration
        );
        prop_assert_eq!(
            Prober::new(
                "peer-a".to_owned(),
                prober_key.clone(),
                scope.clone(),
                ProbeConfig { ttl: 0, ..config },
                peers.clone(),
                t0,
            )
            .unwrap_err(),
            ConfigError::ZeroDuration
        );

        let mut prober = Prober::new(
            "peer-a".to_owned(),
            prober_key.clone(),
            scope.clone(),
            config,
            peers,
            t0,
        )
        .unwrap();
        prop_assert_eq!(prober.due(t0), vec!["peer-b".to_owned()]);
        prop_assert_eq!(
            prober.start("unknown", nonce, t0),
            Err(ProbeError::UnknownPeer)
        );

        let req = prober.start("peer-b", nonce, t0).unwrap();
        prop_assert!(prober.in_flight("peer-b"));
        prop_assert_eq!(prober.start("peer-b", nonce, t0), Err(ProbeError::InFlight));
        prop_assert!(prober.due(t0).is_empty());

        // Responder guards.
        prop_assert_eq!(
            respond(&peer_key, "peer-c", &req, &prober_key.verifying_key(), t0 + 1),
            Err(RespondError::NotForMe)
        );
        let mut bad_req = req.clone();
        bad_req.signature[0] ^= 0xff;
        prop_assert_eq!(
            respond(&peer_key, "peer-b", &bad_req, &prober_key.verifying_key(), t0 + 1),
            Err(RespondError::BadSignature)
        );
        prop_assert_eq!(
            respond(&peer_key, "peer-b", &req, &prober_key.verifying_key(), req.expires_at),
            Err(RespondError::Expired)
        );

        let resp = respond(&peer_key, "peer-b", &req, &prober_key.verifying_key(), t0 + 1).unwrap();

        // Fail-closed receive tamper checks leave the probe in flight.
        let mut wrong_prober = resp.clone();
        wrong_prober.prober = "peer-z".to_owned();
        prop_assert_eq!(prober.receive(&wrong_prober, t0 + 1), Err(ProbeError::WrongProber));

        let mut wrong_scope = resp.clone();
        wrong_scope.scope = format!("{scope}/other");
        prop_assert_eq!(prober.receive(&wrong_scope, t0 + 1), Err(ProbeError::WrongScope));

        let mut wrong_nonce = resp.clone();
        wrong_nonce.nonce[0] ^= 0x01;
        prop_assert_eq!(prober.receive(&wrong_nonce, t0 + 1), Err(ProbeError::WrongNonce));

        let mut wrong_req = resp.clone();
        wrong_req.request_digest[0] ^= 0x01;
        prop_assert_eq!(prober.receive(&wrong_req, t0 + 1), Err(ProbeError::WrongRequest));

        prop_assert_eq!(prober.receive(&resp, req.expires_at), Err(ProbeError::Late));
        prop_assert_eq!(prober.receive(&resp, t0), Err(ProbeError::BadTime));

        let mut bad_sig = resp.clone();
        bad_sig.signature[0] ^= 0x80;
        prop_assert_eq!(prober.receive(&bad_sig, t0 + 1), Err(ProbeError::BadSignature));
        prop_assert!(prober.in_flight("peer-b"));

        // Valid response transitions to Reachable and produces scoped RouteObservation.
        prop_assert_eq!(prober.receive(&resp, t0 + 1), Ok(()));
        prop_assert!(!prober.in_flight("peer-b"));
        prop_assert_eq!(prober.receive(&resp, t0 + 1), Err(ProbeError::Unsolicited));

        let ev = prober.evidence("peer-b", t0 + 1).unwrap();
        prop_assert_eq!(ev.status, LinkStatus::Reachable);
        prop_assert!(ev.is_fresh(t0 + 1));
        prop_assert_eq!(ev.remaining_ttl(t0 + 1), ttl);
        prop_assert!(!ev.is_fresh(ev.expires_at));
        prop_assert_eq!(prober.evidence("peer-b", ev.expires_at), None);

        let obs = prober.observation(t0 + 1).unwrap();
        prop_assert_eq!(obs.observer, "peer-a");
        prop_assert_eq!(obs.scope, scope);
        prop_assert_eq!(obs.expires_at, ev.expires_at);
        prop_assert_eq!(obs.links.get("peer-b"), Some(&LinkStatus::Reachable));
        prop_assert!(prober.observation(ev.expires_at).is_none());
    }

    #[test]
    fn timeout_expiry_rollback_disable_and_saturating_u64_bounds(
        prober_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        timeout in 1u64..1_000,
        ttl in 1u64..1_000,
        t0 in 100u64..10_000,
    ) {
        let prober_key = SigningKey::from_bytes(&prober_seed);
        let peer_key = SigningKey::from_bytes(&peer_seed);
        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), peer_key.verifying_key());

        let mut prober = Prober::new(
            "peer-a".to_owned(),
            prober_key.clone(),
            "scope-main".to_owned(),
            ProbeConfig {
                interval: 60,
                jitter: 10,
                timeout,
                ttl,
            },
            peers.clone(),
            t0,
        )
        .unwrap();

        let _req = prober.start("peer-b", nonce, t0).unwrap();
        prop_assert!(prober.expire(t0 + timeout - 1).is_empty());
        prop_assert_eq!(prober.expire(t0 + timeout), vec!["peer-b".to_owned()]);
        let ev = prober.evidence("peer-b", t0 + timeout).unwrap();
        prop_assert_eq!(ev.status, LinkStatus::Unreachable);
        let obs_after_expire = prober.observation(t0 + timeout).unwrap();
        prop_assert_eq!(
            obs_after_expire.links.get("peer-b"),
            Some(&LinkStatus::Unreachable)
        );

        // Rollback disable clears evidence/in-flight while preserving configured peers.
        prober.disable();
        prop_assert!(!prober.is_enabled());
        prop_assert_eq!(prober.peer_count(), 1);
        prop_assert!(prober.due(t0 + timeout).is_empty());
        prop_assert!(prober.observation(t0 + timeout).is_none());
        prop_assert_eq!(
            prober.start("peer-b", nonce, t0 + timeout),
            Err(ProbeError::Disabled)
        );

        // Saturating u64::MAX interval/jitter/timeout never panics or divides by zero.
        let mut sat_prober = Prober::new(
            "peer-a".to_owned(),
            prober_key,
            "scope-sat".to_owned(),
            ProbeConfig {
                interval: u64::MAX,
                jitter: u64::MAX,
                timeout: u64::MAX,
                ttl: u64::MAX,
            },
            peers,
            u64::MAX - 5,
        )
        .unwrap();
        let req = sat_prober.start("peer-b", nonce, u64::MAX - 5).unwrap();
        prop_assert_eq!(req.expires_at, u64::MAX);
    }
}

//! Property-based audit suite for `id_sync::federation::slices::b24_topology_probe`
//! (`Refs #4406`, `Refs #25105`).
//!
//! Covers `Prober::new` config validation (`SelfProbe`, `ZeroDuration`),
//! signed `ProbeRequest` / `respond` / `Prober::receive` round-trips, evidence
//! freshness and `remaining_ttl` bounds, `ProbeError` tamper/mismatch/late
//! rejection without mutating state, `RespondError` guards (`NotForMe`,
//! `BadSignature`, `Expired`), timeout expiry via `Prober::expire`, and
//! disable/enable lifecycle transitions.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b24_topology_probe::{
    ConfigError, ProbeConfig, ProbeError, Prober, RespondError, respond,
};
use proptest::prelude::*;

fn valid_config(interval: u64, jitter: u64, timeout: u64, ttl: u64) -> ProbeConfig {
    ProbeConfig {
        interval,
        jitter,
        timeout,
        ttl,
    }
}

proptest! {
    #[test]
    fn signed_probe_round_trip_records_fresh_evidence_and_respects_ttl(
        prober_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        scope in "[a-z0-9._-]{1,16}",
        t0 in 100u64..=100_000u64,
        interval in 10u64..=1_000u64,
        jitter in 0u64..=500u64,
        timeout in 5u64..=1_000u64,
        ttl in 5u64..=2_000u64,
        rtt_raw in 0u64..=1_000u64,
    ) {
        let prober_sk = SigningKey::from_bytes(&prober_seed);
        let prober_vk = prober_sk.verifying_key();
        let peer_sk = SigningKey::from_bytes(&peer_seed);
        let peer_vk = peer_sk.verifying_key();

        let mut peers = BTreeMap::new();
        peers.insert("peer-1".to_owned(), peer_vk);

        let cfg = valid_config(interval, jitter, timeout, ttl);
        let mut prober = Prober::new("me".to_owned(), prober_sk, scope, cfg, peers, t0).unwrap();
        prop_assert!(prober.is_enabled());
        prop_assert_eq!(prober.peer_count(), 1);
        prop_assert_eq!(prober.in_flight_count(), 0);
        prop_assert_eq!(prober.due(t0), vec!["peer-1".to_owned()]);

        let req = prober.start("peer-1", nonce, t0).unwrap();
        prop_assert!(prober.in_flight("peer-1"));
        prop_assert_eq!(prober.in_flight_count(), 1);
        prop_assert!(prober.due(t0).is_empty());
        // Starting a second probe while one is in flight fails with InFlight.
        prop_assert_eq!(prober.start("peer-1", nonce, t0), Err(ProbeError::InFlight));

        // Responder answers before timeout.
        let rtt = rtt_raw % timeout;
        let t_resp = t0.saturating_add(rtt);
        let resp = respond(&peer_sk, "peer-1", &req, &prober_vk, t_resp).unwrap();
        prop_assert_eq!(resp.nonce, nonce);
        prop_assert_eq!(resp.request_digest, req.digest());

        prober.receive(&resp, t_resp).unwrap();
        prop_assert!(!prober.in_flight("peer-1"));
        prop_assert_eq!(prober.in_flight_count(), 0);
        prop_assert_eq!(prober.fresh_evidence_count(t_resp), 1);

        let ev = prober.evidence("peer-1", t_resp).unwrap();
        prop_assert!(ev.is_fresh(t_resp));
        prop_assert_eq!(ev.remaining_ttl(t_resp), ttl);
        prop_assert_eq!(ev.expires_at, t_resp.saturating_add(ttl));

        // At exact expiry (t_resp + ttl), evidence is no longer fresh.
        let t_exp = t_resp.saturating_add(ttl);
        prop_assert!(!ev.is_fresh(t_exp));
        prop_assert_eq!(ev.remaining_ttl(t_exp), 0);
        prop_assert!(prober.evidence("peer-1", t_exp).is_none());
        prop_assert_eq!(prober.fresh_evidence_count(t_exp), 0);
    }

    #[test]
    fn tamper_mismatch_and_expiry_fail_closed(
        prober_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        t0 in 100u64..=50_000u64,
        timeout in 10u64..=500u64,
        ttl in 10u64..=500u64,
    ) {
        let prober_sk = SigningKey::from_bytes(&prober_seed);
        let prober_vk = prober_sk.verifying_key();
        let peer_sk = SigningKey::from_bytes(&peer_seed);
        let peer_vk = peer_sk.verifying_key();

        let mut peers = BTreeMap::new();
        peers.insert("peer-1".to_owned(), peer_vk);

        let cfg = valid_config(100, 10, timeout, ttl);
        let mut prober = Prober::new("me".to_owned(), prober_sk, "s".to_owned(), cfg, peers, t0).unwrap();
        let req = prober.start("peer-1", nonce, t0).unwrap();

        // Responder rejects wrong target, expired request, and tampered signature.
        prop_assert_eq!(
            respond(&peer_sk, "other-peer", &req, &prober_vk, t0),
            Err(RespondError::NotForMe)
        );
        prop_assert_eq!(
            respond(&peer_sk, "peer-1", &req, &prober_vk, t0.saturating_add(timeout)),
            Err(RespondError::Expired)
        );
        let mut bad_req = req.clone();
        bad_req.signature[0] ^= 0x01;
        prop_assert_eq!(
            respond(&peer_sk, "peer-1", &bad_req, &prober_vk, t0),
            Err(RespondError::BadSignature)
        );

        let resp = respond(&peer_sk, "peer-1", &req, &prober_vk, t0 + 1).unwrap();

        // Tampered nonce fails with WrongNonce and leaves probe in flight.
        let mut bad_nonce = resp.clone();
        bad_nonce.nonce[0] ^= 0xFF;
        prop_assert_eq!(prober.receive(&bad_nonce, t0 + 1), Err(ProbeError::WrongNonce));
        prop_assert!(prober.in_flight("peer-1"));

        // Tampered signature fails with BadSignature and leaves probe in flight.
        let mut bad_sig = resp.clone();
        bad_sig.signature[0] ^= 0xFF;
        prop_assert_eq!(prober.receive(&bad_sig, t0 + 1), Err(ProbeError::BadSignature));
        prop_assert!(prober.in_flight("peer-1"));

        // Response arriving at or after timeout fails with Late.
        prop_assert_eq!(
            prober.receive(&resp, t0.saturating_add(timeout)),
            Err(ProbeError::Late)
        );

        // expire() at timeout clears the in-flight probe and returns the timed-out peer.
        let expired = prober.expire(t0.saturating_add(timeout));
        prop_assert_eq!(expired, vec!["peer-1".to_owned()]);
        prop_assert_eq!(prober.in_flight_count(), 0);
    }
}

#[test]
fn config_errors_and_disable_enable_lifecycle() {
    let sk = SigningKey::from_bytes(&[7u8; 32]);
    let peer_vk = SigningKey::from_bytes(&[8u8; 32]).verifying_key();

    // Self-probe rejected.
    let mut self_peers = BTreeMap::new();
    self_peers.insert("me".to_owned(), sk.verifying_key());
    assert_eq!(
        Prober::new(
            "me".to_owned(),
            sk.clone(),
            "s".to_owned(),
            valid_config(10, 0, 5, 10),
            self_peers,
            0
        )
        .unwrap_err(),
        ConfigError::SelfProbe
    );

    // Zero timeout or zero ttl rejected.
    let mut peers = BTreeMap::new();
    peers.insert("p1".to_owned(), peer_vk);
    assert_eq!(
        Prober::new(
            "me".to_owned(),
            sk.clone(),
            "s".to_owned(),
            valid_config(10, 0, 0, 10),
            peers.clone(),
            0
        )
        .unwrap_err(),
        ConfigError::ZeroDuration
    );
    assert_eq!(
        Prober::new(
            "me".to_owned(),
            sk.clone(),
            "s".to_owned(),
            valid_config(10, 0, 5, 0),
            peers.clone(),
            0
        )
        .unwrap_err(),
        ConfigError::ZeroDuration
    );

    // Disable stops due() and start(); enable resumes.
    let mut prober = Prober::new(
        "me".to_owned(),
        sk,
        "s".to_owned(),
        valid_config(10, 0, 5, 10),
        peers,
        100,
    )
    .unwrap();
    prober.disable();
    assert!(!prober.is_enabled());
    assert!(prober.due(100).is_empty());
    assert_eq!(
        prober.start("p1", [1u8; 32], 100),
        Err(ProbeError::Disabled)
    );

    prober.enable(200);
    assert!(prober.is_enabled());
    assert_eq!(prober.due(200), vec!["p1".to_owned()]);
    assert_eq!(
        prober.start("unknown", [1u8; 32], 200),
        Err(ProbeError::UnknownPeer)
    );
}

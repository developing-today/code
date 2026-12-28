//! Property-based tests for [`id_sync::federation::slices::b24_topology_probe`].
//!
//! Covers [`Prober::new`] config validation (`SelfProbe`, `ZeroDuration`),
//! disable/enable gating, full `start -> respond -> receive` cryptographic
//! round-trip and [`Evidence`] TTL boundaries, duplicate in-flight rejection,
//! and refusal invariants for tampered/expired/unsolicited responses.

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b23_routing_state::LinkStatus;
use id_sync::federation::slices::b24_topology_probe::{
    ConfigError, ProbeConfig, ProbeError, Prober, REQUEST_DOMAIN, RESPONSE_DOMAIN, RespondError,
    respond,
};
use proptest::prelude::*;

/// Builds a 32-byte key/nonce strategy.
fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

/// Builds a valid [`ProbeConfig`] with positive `timeout` and `ttl`.
fn arb_probe_config() -> impl Strategy<Value = ProbeConfig> {
    (
        1u64..1_000u64,
        0u64..500u64,
        2u64..1_000u64,
        1u64..2_000u64,
    )
        .prop_map(|(interval, jitter, timeout, ttl)| ProbeConfig {
            interval,
            jitter,
            timeout,
            ttl,
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prober_config_validation_and_disable_enable_invariants(
        me_seed in arb_bytes32(),
        peer_seed in arb_bytes32(),
        nonce in arb_bytes32(),
        cfg in arb_probe_config(),
        now in 100u64..100_000u64,
    ) {
        prop_assert_eq!(REQUEST_DOMAIN, b"id-sync/b24-probe-request/v1");
        prop_assert_eq!(RESPONSE_DOMAIN, b"id-sync/b24-probe-response/v1");

        let me_key = SigningKey::from_bytes(&me_seed);
        let peer_key = SigningKey::from_bytes(&peer_seed);

        // Self-probe must be rejected.
        let mut self_peers = BTreeMap::new();
        self_peers.insert(String::from("node-a"), me_key.verifying_key());
        let self_res = Prober::new(
            String::from("node-a"),
            me_key.clone(),
            String::from("scope-1"),
            cfg,
            self_peers,
            now,
        );
        prop_assert_eq!(self_res.err(), Some(ConfigError::SelfProbe));

        // Zero timeout or zero ttl must be rejected.
        let mut peers = BTreeMap::new();
        peers.insert(String::from("node-b"), peer_key.verifying_key());
        let mut zero_timeout = cfg;
        zero_timeout.timeout = 0;
        prop_assert_eq!(
            Prober::new(
                String::from("node-a"),
                me_key.clone(),
                String::from("scope-1"),
                zero_timeout,
                peers.clone(),
                now,
            )
            .err(),
            Some(ConfigError::ZeroDuration)
        );
        let mut zero_ttl = cfg;
        zero_ttl.ttl = 0;
        prop_assert_eq!(
            Prober::new(
                String::from("node-a"),
                me_key.clone(),
                String::from("scope-1"),
                zero_ttl,
                peers.clone(),
                now,
            )
            .err(),
            Some(ConfigError::ZeroDuration)
        );

        let Ok(mut prober) = Prober::new(
            String::from("node-a"),
            me_key,
            String::from("scope-1"),
            cfg,
            peers,
            now,
        ) else {
            return Err(TestCaseError::fail("valid Prober::new failed"));
        };
        prop_assert!(prober.is_enabled());
        prop_assert_eq!(prober.peer_count(), 1);
        prop_assert_eq!(
            prober.start("unknown-peer", nonce, now),
            Err(ProbeError::UnknownPeer)
        );

        prober.disable();
        prop_assert!(!prober.is_enabled());
        prop_assert_eq!(prober.start("node-b", nonce, now), Err(ProbeError::Disabled));
        prober.enable(now);
        prop_assert!(prober.is_enabled());

        // Stable lowercase error labels are non-empty.
        prop_assert!(!ConfigError::SelfProbe.as_str().is_empty());
        prop_assert!(!ConfigError::ZeroDuration.as_str().is_empty());
        prop_assert!(!RespondError::NotForMe.as_str().is_empty());
        prop_assert!(!RespondError::BadSignature.as_str().is_empty());
        prop_assert!(!RespondError::Expired.as_str().is_empty());
        for err in [
            ProbeError::Disabled,
            ProbeError::UnknownPeer,
            ProbeError::InFlight,
            ProbeError::Unsolicited,
            ProbeError::WrongProber,
            ProbeError::WrongScope,
            ProbeError::WrongNonce,
            ProbeError::WrongRequest,
            ProbeError::BadTime,
            ProbeError::Late,
            ProbeError::BadSignature,
        ] {
            prop_assert!(!err.as_str().is_empty());
        }
    }

    #[test]
    fn probe_start_respond_receive_roundtrip_and_evidence_ttl(
        me_seed in arb_bytes32(),
        peer_seed in arb_bytes32(),
        nonce in arb_bytes32(),
        cfg in arb_probe_config(),
        t0 in 1_000u64..100_000u64,
    ) {
        let me_key = SigningKey::from_bytes(&me_seed);
        let peer_key = SigningKey::from_bytes(&peer_seed);
        let mut peers = BTreeMap::new();
        peers.insert(String::from("node-b"), peer_key.verifying_key());

        let Ok(mut prober) = Prober::new(
            String::from("node-a"),
            me_key.clone(),
            String::from("scope-1"),
            cfg,
            peers,
            t0,
        ) else {
            return Err(TestCaseError::fail("Prober::new failed"));
        };

        let Ok(req) = prober.start("node-b", nonce, t0) else {
            return Err(TestCaseError::fail("Prober::start failed"));
        };
        prop_assert!(prober.in_flight("node-b"));
        prop_assert_eq!(prober.in_flight_count(), 1);
        prop_assert_eq!(prober.start("node-b", nonce, t0), Err(ProbeError::InFlight));

        let t_resp = t0.saturating_add(1);
        let Ok(resp) = respond(&peer_key, "node-b", &req, &me_key.verifying_key(), t_resp) else {
            return Err(TestCaseError::fail("respond failed on valid ProbeRequest"));
        };
        prop_assert!(prober.receive(&resp, t_resp).is_ok());
        prop_assert!(!prober.in_flight("node-b"));
        prop_assert_eq!(prober.in_flight_count(), 0);
        prop_assert_eq!(prober.fresh_evidence_count(t_resp), 1);

        let Some(ev) = prober.evidence("node-b", t_resp) else {
            return Err(TestCaseError::fail("expected fresh Evidence after receive"));
        };
        prop_assert_eq!(ev.status, LinkStatus::Reachable);
        prop_assert!(ev.is_fresh(t_resp));
        prop_assert_eq!(ev.remaining_ttl(t_resp), cfg.ttl);

        let t_expired = t_resp.saturating_add(cfg.ttl);
        prop_assert!(!ev.is_fresh(t_expired));
        prop_assert_eq!(ev.remaining_ttl(t_expired), 0);
        prop_assert!(prober.evidence("node-b", t_expired).is_none());
    }

    #[test]
    fn respond_and_receive_tamper_and_expiry_refusal_invariants(
        me_seed in arb_bytes32(),
        peer_seed in arb_bytes32(),
        nonce in arb_bytes32(),
        cfg in arb_probe_config(),
        t0 in 1_000u64..100_000u64,
    ) {
        let me_key = SigningKey::from_bytes(&me_seed);
        let peer_key = SigningKey::from_bytes(&peer_seed);
        let mut peers = BTreeMap::new();
        peers.insert(String::from("node-b"), peer_key.verifying_key());

        let Ok(mut prober) = Prober::new(
            String::from("node-a"),
            me_key.clone(),
            String::from("scope-1"),
            cfg,
            peers,
            t0,
        ) else {
            return Err(TestCaseError::fail("Prober::new failed"));
        };

        let Ok(req) = prober.start("node-b", nonce, t0) else {
            return Err(TestCaseError::fail("Prober::start failed"));
        };

        // respond() refusals: NotForMe, BadSignature, Expired.
        prop_assert_eq!(
            respond(&peer_key, "node-other", &req, &me_key.verifying_key(), t0),
            Err(RespondError::NotForMe)
        );
        let mut bad_req = req.clone();
        bad_req.signature[0] ^= 0xFF;
        prop_assert_eq!(
            respond(&peer_key, "node-b", &bad_req, &me_key.verifying_key(), t0),
            Err(RespondError::BadSignature)
        );
        prop_assert_eq!(
            respond(&peer_key, "node-b", &req, &me_key.verifying_key(), req.expires_at),
            Err(RespondError::Expired)
        );

        let t_resp = t0.saturating_add(1);
        let Ok(valid_resp) = respond(&peer_key, "node-b", &req, &me_key.verifying_key(), t_resp) else {
            return Err(TestCaseError::fail("respond failed"));
        };

        // receive() tamper refusals preserve in-flight state.
        let mut wrong_prober = valid_resp.clone();
        wrong_prober.prober = String::from("node-x");
        prop_assert_eq!(prober.receive(&wrong_prober, t_resp), Err(ProbeError::WrongProber));

        let mut wrong_scope = valid_resp.clone();
        wrong_scope.scope = String::from("scope-x");
        prop_assert_eq!(prober.receive(&wrong_scope, t_resp), Err(ProbeError::WrongScope));

        let mut wrong_nonce = valid_resp.clone();
        wrong_nonce.nonce[0] ^= 0x01;
        prop_assert_eq!(prober.receive(&wrong_nonce, t_resp), Err(ProbeError::WrongNonce));

        let mut wrong_req = valid_resp.clone();
        wrong_req.request_digest[0] ^= 0x01;
        prop_assert_eq!(prober.receive(&wrong_req, t_resp), Err(ProbeError::WrongRequest));

        prop_assert_eq!(prober.receive(&valid_resp, req.expires_at), Err(ProbeError::Late));

        let mut bad_time = valid_resp.clone();
        bad_time.responded_at = t0.saturating_sub(1);
        prop_assert_eq!(prober.receive(&bad_time, t_resp), Err(ProbeError::BadTime));

        let mut bad_sig = valid_resp.clone();
        bad_sig.signature[0] ^= 0xFF;
        prop_assert_eq!(prober.receive(&bad_sig, t_resp), Err(ProbeError::BadSignature));

        // Still in flight; expire() clears it and marks Unreachable.
        prop_assert!(prober.in_flight("node-b"));
        let expired = prober.expire(req.expires_at);
        prop_assert_eq!(expired, vec![String::from("node-b")]);
        prop_assert!(!prober.in_flight("node-b"));
        prop_assert_eq!(prober.receive(&valid_resp, t_resp), Err(ProbeError::Unsolicited));
    }
}

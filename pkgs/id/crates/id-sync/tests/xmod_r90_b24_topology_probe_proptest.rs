//! Property-based tests for `id_sync::federation::slices::b24_topology_probe`.
//!
//! Covers nonce-bound probe request/response round-trips, responder and
//! receiver refusal semantics (ensuring refusals mutate no state), timeout
//! expiry to `LinkStatus::Unreachable`, disable/enable rollback behavior,
//! configuration validation, and preimage domain separation.

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b23_routing_state::LinkStatus;
use id_sync::federation::slices::b24_topology_probe::{
    ConfigError, Evidence, ProbeConfig, ProbeError, Prober, REQUEST_DOMAIN, RESPONSE_DOMAIN,
    RespondError, respond,
};
use proptest::prelude::*;

fn arb_seed() -> impl Strategy<Value = [u8; 32]> {
    any::<[u8; 32]>()
}

fn arb_ident() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,15}"
}

fn arb_config() -> impl Strategy<Value = ProbeConfig> {
    (1u64..1_000, 0u64..500, 2u64..500, 1u64..1_000).prop_map(|(interval, jitter, timeout, ttl)| {
        ProbeConfig {
            interval,
            jitter,
            timeout,
            ttl,
        }
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_probe_roundtrip_evidence_and_observation(
        prober_seed in arb_seed(),
        peer_seed in arb_seed(),
        nonce in arb_seed(),
        me in arb_ident(),
        peer in arb_ident(),
        scope in arb_ident(),
        config in arb_config(),
        start_at in 10u64..100_000,
    ) {
        prop_assume!(me != peer);
        prop_assume!(prober_seed != peer_seed);

        let prober_sk = SigningKey::from_bytes(&prober_seed);
        let peer_sk = SigningKey::from_bytes(&peer_seed);
        let mut peers = BTreeMap::new();
        peers.insert(peer.clone(), peer_sk.verifying_key());

        let mut prober = match Prober::new(
            me.clone(),
            prober_sk.clone(),
            scope.clone(),
            config,
            peers,
            start_at,
        ) {
            Ok(p) => p,
            Err(err) => {
                prop_assert!(false, "Prober::new failed: {err:?}");
                return Ok(());
            }
        };

        prop_assert_eq!(prober.due(start_at), vec![peer.clone()]);
        let req = match prober.start(&peer, nonce, start_at) {
            Ok(r) => r,
            Err(err) => {
                prop_assert!(false, "start failed: {err:?}");
                return Ok(());
            }
        };
        prop_assert!(prober.in_flight(&peer));
        prop_assert_eq!(prober.in_flight_count(), 1);
        prop_assert_eq!(prober.start(&peer, nonce, start_at), Err(ProbeError::InFlight));
        prop_assert!(prober.due(start_at).is_empty());

        let resp_at = start_at + 1;
        let resp = match respond(&peer_sk, &peer, &req, &prober_sk.verifying_key(), resp_at) {
            Ok(r) => r,
            Err(err) => {
                prop_assert!(false, "respond failed: {err:?}");
                return Ok(());
            }
        };
        prop_assert!(req.preimage().starts_with(REQUEST_DOMAIN));
        prop_assert!(resp.preimage().starts_with(RESPONSE_DOMAIN));

        let recv_at = resp_at;
        prop_assert_eq!(prober.receive(&resp, recv_at), Ok(()));
        prop_assert!(!prober.in_flight(&peer));
        prop_assert_eq!(prober.in_flight_count(), 0);

        let expected_ev = Evidence {
            status: LinkStatus::Reachable,
            observed_at: recv_at,
            expires_at: recv_at.saturating_add(config.ttl),
        };
        prop_assert_eq!(prober.evidence(&peer, recv_at), Some(expected_ev));
        prop_assert!(expected_ev.is_fresh(recv_at));
        prop_assert_eq!(expected_ev.remaining_ttl(recv_at), config.ttl);
        prop_assert_eq!(prober.fresh_evidence_count(recv_at), 1);

        let obs = prober.observation(recv_at);
        prop_assert!(obs.is_some());
        if let Some(obs) = obs {
            prop_assert_eq!(obs.observer.as_str(), me.as_str());
            prop_assert_eq!(obs.scope.as_str(), scope.as_str());
            prop_assert_eq!(obs.expires_at, expected_ev.expires_at);
            prop_assert_eq!(obs.links.get(&peer), Some(&LinkStatus::Reachable));
        }

        // At and after expires_at, evidence and observation are expired.
        prop_assert_eq!(prober.evidence(&peer, expected_ev.expires_at), None);
        prop_assert!(prober.observation(expected_ev.expires_at).is_none());
        prop_assert_eq!(prober.fresh_evidence_count(expected_ev.expires_at), 0);
    }

    #[test]
    fn prop_respond_rejects_wrong_target_bad_sig_and_expired(
        prober_seed in arb_seed(),
        peer_seed in arb_seed(),
        nonce in arb_seed(),
        config in arb_config(),
        start_at in 10u64..100_000,
        flip_idx in 0usize..64,
    ) {
        let prober_sk = SigningKey::from_bytes(&prober_seed);
        let peer_sk = SigningKey::from_bytes(&peer_seed);
        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), peer_sk.verifying_key());

        let mut prober = match Prober::new(
            "peer-a".to_owned(),
            prober_sk.clone(),
            "scope-main".to_owned(),
            config,
            peers,
            start_at,
        ) {
            Ok(p) => p,
            Err(err) => {
                prop_assert!(false, "Prober::new failed: {err:?}");
                return Ok(());
            }
        };
        let req = match prober.start("peer-b", nonce, start_at) {
            Ok(r) => r,
            Err(err) => {
                prop_assert!(false, "start failed: {err:?}");
                return Ok(());
            }
        };

        prop_assert_eq!(
            respond(&peer_sk, "peer-other", &req, &prober_sk.verifying_key(), start_at),
            Err(RespondError::NotForMe)
        );

        let mut bad_sig_req = req.clone();
        bad_sig_req.signature[flip_idx] ^= 0x01;
        prop_assert_ne!(bad_sig_req.digest(), req.digest());
        prop_assert_eq!(
            respond(&peer_sk, "peer-b", &bad_sig_req, &prober_sk.verifying_key(), start_at),
            Err(RespondError::BadSignature)
        );

        prop_assert_eq!(
            respond(&peer_sk, "peer-b", &req, &prober_sk.verifying_key(), req.expires_at),
            Err(RespondError::Expired)
        );
    }

    #[test]
    fn prop_receive_refusals_preserve_in_flight_state(
        prober_seed in arb_seed(),
        peer_seed in arb_seed(),
        nonce in arb_seed(),
        config in arb_config(),
        start_at in 10u64..100_000,
        flip_idx in 0usize..64,
    ) {
        let prober_sk = SigningKey::from_bytes(&prober_seed);
        let peer_sk = SigningKey::from_bytes(&peer_seed);
        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), peer_sk.verifying_key());

        let mut prober = match Prober::new(
            "peer-a".to_owned(),
            prober_sk.clone(),
            "scope-main".to_owned(),
            config,
            peers,
            start_at,
        ) {
            Ok(p) => p,
            Err(err) => {
                prop_assert!(false, "Prober::new failed: {err:?}");
                return Ok(());
            }
        };
        let req = match prober.start("peer-b", nonce, start_at) {
            Ok(r) => r,
            Err(err) => {
                prop_assert!(false, "start failed: {err:?}");
                return Ok(());
            }
        };
        let resp = match respond(&peer_sk, "peer-b", &req, &prober_sk.verifying_key(), start_at + 1) {
            Ok(r) => r,
            Err(err) => {
                prop_assert!(false, "respond failed: {err:?}");
                return Ok(());
            }
        };

        let mut wrong_prober = resp.clone();
        wrong_prober.prober = "peer-z".to_owned();
        prop_assert_eq!(prober.receive(&wrong_prober, start_at + 1), Err(ProbeError::WrongProber));

        let mut wrong_scope = resp.clone();
        wrong_scope.scope = "scope-other".to_owned();
        prop_assert_eq!(prober.receive(&wrong_scope, start_at + 1), Err(ProbeError::WrongScope));

        let mut wrong_nonce = resp.clone();
        wrong_nonce.nonce[0] ^= 0xFF;
        prop_assert_eq!(prober.receive(&wrong_nonce, start_at + 1), Err(ProbeError::WrongNonce));

        let mut wrong_req = resp.clone();
        wrong_req.request_digest[0] ^= 0xFF;
        prop_assert_eq!(prober.receive(&wrong_req, start_at + 1), Err(ProbeError::WrongRequest));

        // Late at expires_at
        prop_assert_eq!(prober.receive(&resp, req.expires_at), Err(ProbeError::Late));

        // BadTime: responded_at > now
        prop_assert_eq!(prober.receive(&resp, start_at), Err(ProbeError::BadTime));

        // BadSignature
        let mut bad_sig = resp.clone();
        bad_sig.signature[flip_idx] ^= 0x01;
        prop_assert_eq!(prober.receive(&bad_sig, start_at + 1), Err(ProbeError::BadSignature));

        // Unsolicited responder
        let mut unsol = resp;
        unsol.responder = "peer-unknown".to_owned();
        prop_assert_eq!(prober.receive(&unsol, start_at + 1), Err(ProbeError::Unsolicited));

        // All refusals must leave in-flight state intact and record zero evidence.
        prop_assert!(prober.in_flight("peer-b"));
        prop_assert_eq!(prober.evidence("peer-b", start_at + 1), None);
    }

    #[test]
    fn prop_expire_marks_unreachable_and_disable_clears_state(
        prober_seed in arb_seed(),
        peer_a_seed in arb_seed(),
        peer_b_seed in arb_seed(),
        nonce_a in arb_seed(),
        nonce_b in arb_seed(),
        config in arb_config(),
        start_at in 10u64..100_000,
    ) {
        let prober_sk = SigningKey::from_bytes(&prober_seed);
        let peer_a_sk = SigningKey::from_bytes(&peer_a_seed);
        let peer_b_sk = SigningKey::from_bytes(&peer_b_seed);
        let mut peers = BTreeMap::new();
        peers.insert("peer-a".to_owned(), peer_a_sk.verifying_key());
        peers.insert("peer-b".to_owned(), peer_b_sk.verifying_key());

        let mut prober = match Prober::new(
            "me".to_owned(),
            prober_sk,
            "scope".to_owned(),
            config,
            peers,
            start_at,
        ) {
            Ok(p) => p,
            Err(err) => {
                prop_assert!(false, "Prober::new failed: {err:?}");
                return Ok(());
            }
        };

        let req_a = match prober.start("peer-a", nonce_a, start_at) {
            Ok(r) => r,
            Err(err) => {
                prop_assert!(false, "start peer-a failed: {err:?}");
                return Ok(());
            }
        };
        prop_assert!(prober.start("peer-b", nonce_b, start_at).is_ok());

        let expired = prober.expire(req_a.expires_at);
        prop_assert_eq!(expired, vec!["peer-a".to_owned(), "peer-b".to_owned()]);
        prop_assert_eq!(prober.in_flight_count(), 0);
        prop_assert_eq!(
            prober.evidence("peer-a", req_a.expires_at).map(|e| e.status),
            Some(LinkStatus::Unreachable)
        );

        prober.disable();
        prop_assert!(!prober.is_enabled());
        prop_assert_eq!(prober.peer_count(), 2);
        prop_assert_eq!(prober.fresh_evidence_count(req_a.expires_at), 0);
        prop_assert!(prober.due(req_a.expires_at).is_empty());
        prop_assert_eq!(prober.start("peer-a", nonce_a, req_a.expires_at), Err(ProbeError::Disabled));

        let resume_at = req_a.expires_at + 10;
        prober.enable(resume_at);
        prop_assert!(prober.is_enabled());
        prop_assert_eq!(prober.due(resume_at), vec!["peer-a".to_owned(), "peer-b".to_owned()]);
    }
}

#[test]
fn config_rejects_self_probe_and_zero_durations() {
    let sk = SigningKey::from_bytes(&[3u8; 32]);
    let mut self_peers = BTreeMap::new();
    self_peers.insert("self-node".to_owned(), sk.verifying_key());

    let valid_cfg = ProbeConfig {
        interval: 10,
        jitter: 2,
        timeout: 5,
        ttl: 30,
    };
    assert_eq!(
        Prober::new(
            "self-node".to_owned(),
            sk.clone(),
            "s".to_owned(),
            valid_cfg,
            self_peers,
            0
        )
        .err(),
        Some(ConfigError::SelfProbe)
    );

    let zero_timeout = ProbeConfig {
        timeout: 0,
        ..valid_cfg
    };
    assert_eq!(
        Prober::new(
            "self-node".to_owned(),
            sk.clone(),
            "s".to_owned(),
            zero_timeout,
            BTreeMap::new(),
            0
        )
        .err(),
        Some(ConfigError::ZeroDuration)
    );

    let zero_ttl = ProbeConfig {
        ttl: 0,
        ..valid_cfg
    };
    assert_eq!(
        Prober::new(
            "self-node".to_owned(),
            sk,
            "s".to_owned(),
            zero_ttl,
            BTreeMap::new(),
            0
        )
        .err(),
        Some(ConfigError::ZeroDuration)
    );
}

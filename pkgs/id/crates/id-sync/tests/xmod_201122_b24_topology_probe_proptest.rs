//! Property-based tests for B24 nonce-bound topology probes
//! (`id_sync::federation::slices::b24_topology_probe`, Refs #10265).
//!
//! Covers preimage domain separation and SHA-256 request digest binding,
//! `Prober::new` configuration validation and precedence, signed probe
//! roundtrips, nonce-derived jitter scheduling, `respond` and `receive`
//! refusal atomicity/precedence, `expire` ordering and timeout evidence,
//! `RouteObservation` minimum-expiry projection, `disable`/`enable` rollback,
//! and saturating `u64::MAX` timestamp boundaries.

use std::collections::BTreeMap;

use ed25519_dalek::{Signer, SigningKey, VerifyingKey};
use id_sync::federation::slices::b23_routing_state::LinkStatus;
use id_sync::federation::slices::b24_topology_probe::{
    ConfigError, Evidence, ProbeConfig, ProbeError, ProbeRequest, ProbeResponse, Prober,
    REQUEST_DOMAIN, RESPONSE_DOMAIN, RespondError, respond,
};
use proptest::prelude::*;
use sha2::{Digest, Sha256};

fn signing_key_from_seed(seed: [u8; 32]) -> SigningKey {
    SigningKey::from_bytes(&seed)
}

fn peer_id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{0,11}"
}

fn scope_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9:/._-]{0,16}"
}

fn non_zero_u64() -> impl Strategy<Value = u64> {
    1u64..=10_000u64
}

fn single_peer_map(peer: &str, key: &SigningKey) -> BTreeMap<String, VerifyingKey> {
    let mut peers = BTreeMap::new();
    peers.insert(peer.to_owned(), key.verifying_key());
    peers
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_preimage_domain_framing_and_digest_binding(
        prober in peer_id_strategy(),
        target in peer_id_strategy(),
        scope in scope_strategy(),
        nonce in any::<[u8; 32]>(),
        sent_at in any::<u64>(),
        expires_at in any::<u64>(),
        responded_at in any::<u64>(),
        sig_seed in any::<[u8; 32]>(),
        flip_byte in 0usize..64usize,
        flip_bit in 0u8..8u8,
    ) {
        let sk = signing_key_from_seed(sig_seed);
        let mut req = ProbeRequest {
            prober: prober.clone(),
            target: target.clone(),
            scope: scope.clone(),
            nonce,
            sent_at,
            expires_at,
            signature: [0u8; 64],
        };
        let pre = req.preimage();
        prop_assert!(pre.starts_with(REQUEST_DOMAIN));

        req.signature = sk.sign(&pre).to_bytes();
        let digest = req.digest();

        let mut expected_hasher = Sha256::new();
        expected_hasher.update(&pre);
        expected_hasher.update(req.signature);
        let expected_digest: [u8; 32] = expected_hasher.finalize().into();
        prop_assert_eq!(digest, expected_digest);

        let mut tampered_sig = req.clone();
        tampered_sig.signature[flip_byte] ^= 1u8 << flip_bit;
        prop_assert_ne!(tampered_sig.digest(), digest);

        let mut tampered_nonce = req.clone();
        tampered_nonce.nonce[flip_byte % 32] ^= 1u8 << flip_bit;
        prop_assert_ne!(tampered_nonce.preimage(), pre.clone());
        prop_assert_ne!(tampered_nonce.digest(), digest);

        let resp = ProbeResponse {
            responder: target,
            prober,
            scope,
            nonce,
            request_digest: digest,
            responded_at,
            signature: [0u8; 64],
        };
        let resp_pre = resp.preimage();
        prop_assert!(resp_pre.starts_with(RESPONSE_DOMAIN));
        prop_assert_ne!(resp_pre, pre);
    }

    #[test]
    fn prop_length_prefix_prevents_field_boundary_ambiguity(
        prefix in "[a-z]{1,6}",
        middle in "[a-z]{1,6}",
        suffix in "[a-z]{1,6}",
        scope in scope_strategy(),
        nonce in any::<[u8; 32]>(),
        sent_at in any::<u64>(),
        expires_at in any::<u64>(),
    ) {
        let req_a = ProbeRequest {
            prober: format!("{prefix}{middle}"),
            target: suffix.clone(),
            scope: scope.clone(),
            nonce,
            sent_at,
            expires_at,
            signature: [0u8; 64],
        };
        let req_b = ProbeRequest {
            prober: prefix,
            target: format!("{middle}{suffix}"),
            scope,
            nonce,
            sent_at,
            expires_at,
            signature: [0u8; 64],
        };
        prop_assert_ne!(req_a.preimage(), req_b.preimage());
    }

    #[test]
    fn prop_config_validation_and_precedence(
        me in peer_id_strategy(),
        other in peer_id_strategy(),
        scope in scope_strategy(),
        interval in any::<u64>(),
        jitter in any::<u64>(),
        timeout in 0u64..=5u64,
        ttl in 0u64..=5u64,
        now in any::<u64>(),
        me_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
    ) {
        let me_key = signing_key_from_seed(me_seed);
        let other_key = signing_key_from_seed(other_seed);
        let cfg = ProbeConfig {
            interval,
            jitter,
            timeout,
            ttl,
        };

        // Self-probe takes precedence even when timeout or ttl is zero.
        let mut self_peers = single_peer_map(&me, &me_key);
        if other != me {
            self_peers.insert(other.clone(), other_key.verifying_key());
        }
        let self_res = Prober::new(me.clone(), me_key.clone(), scope.clone(), cfg, self_peers, now);
        prop_assert_eq!(self_res.err(), Some(ConfigError::SelfProbe));

        if other != me {
            let peers = single_peer_map(&other, &other_key);
            let res = Prober::new(me, me_key, scope, cfg, peers, now);
            if timeout == 0 || ttl == 0 {
                prop_assert_eq!(res.err(), Some(ConfigError::ZeroDuration));
            } else {
                let Ok(prober) = res else {
                    prop_assert!(false, "expected valid Prober::new");
                    return Ok(());
                };
                prop_assert!(prober.is_enabled());
                prop_assert_eq!(prober.peer_count(), 1);
                prop_assert_eq!(prober.in_flight_count(), 0);
                prop_assert_eq!(prober.fresh_evidence_count(now), 0);
                prop_assert!(prober.observation(now).is_none());
                prop_assert_eq!(prober.due(now), vec![other]);
            }
        }
    }

    #[test]
    fn prop_signed_roundtrip_records_reachable_evidence_and_expires(
        me_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        scope in scope_strategy(),
        now in 0u64..1_000_000_000u64,
        interval in 0u64..10_000u64,
        jitter in 0u64..10_000u64,
        timeout in 2u64..10_000u64,
        ttl in non_zero_u64(),
        resp_frac in 0u64..1000u64,
        recv_extra_frac in 0u64..1000u64,
    ) {
        let me_key = signing_key_from_seed(me_seed);
        let peer_key = signing_key_from_seed(peer_seed);
        let cfg = ProbeConfig {
            interval,
            jitter,
            timeout,
            ttl,
        };
        let peers = single_peer_map("peer-b", &peer_key);
        let Ok(mut prober) = Prober::new(
            "peer-a".to_owned(),
            me_key.clone(),
            scope.clone(),
            cfg,
            peers,
            now,
        ) else {
            prop_assert!(false, "valid config must construct Prober");
            return Ok(());
        };

        let Ok(req) = prober.start("peer-b", nonce, now) else {
            prop_assert!(false, "start must succeed for configured peer");
            return Ok(());
        };
        prop_assert_eq!(req.prober.as_str(), "peer-a");
        prop_assert_eq!(req.target.as_str(), "peer-b");
        prop_assert_eq!(req.scope.as_str(), scope.as_str());
        prop_assert_eq!(req.nonce, nonce);
        prop_assert_eq!(req.sent_at, now);
        prop_assert_eq!(req.expires_at, now.saturating_add(timeout));
        prop_assert!(prober.in_flight("peer-b"));
        prop_assert_eq!(prober.in_flight_count(), 1);
        prop_assert_eq!(prober.start("peer-b", nonce, now), Err(ProbeError::InFlight));
        prop_assert_eq!(prober.start("unknown", nonce, now), Err(ProbeError::UnknownPeer));

        let resp_offset = resp_frac % timeout;
        let resp_at = now + resp_offset;
        let remaining_before_timeout = timeout - resp_offset;
        let recv_at = resp_at + (recv_extra_frac % remaining_before_timeout);

        let Ok(resp) = respond(&peer_key, "peer-b", &req, &me_key.verifying_key(), resp_at) else {
            prop_assert!(false, "respond must succeed before timeout");
            return Ok(());
        };
        prop_assert_eq!(resp.request_digest, req.digest());
        prop_assert_eq!(resp.responded_at, resp_at);

        prop_assert_eq!(prober.receive(&resp, recv_at), Ok(()));
        prop_assert!(!prober.in_flight("peer-b"));
        prop_assert_eq!(prober.in_flight_count(), 0);
        prop_assert_eq!(prober.receive(&resp, recv_at), Err(ProbeError::Unsolicited));

        let expected_expiry = recv_at.saturating_add(ttl);
        let expected_ev = Evidence {
            status: LinkStatus::Reachable,
            observed_at: recv_at,
            expires_at: expected_expiry,
        };
        prop_assert_eq!(prober.evidence("peer-b", recv_at), Some(expected_ev));
        prop_assert_eq!(prober.fresh_evidence_count(recv_at), 1);

        let Some(obs) = prober.observation(recv_at) else {
            prop_assert!(false, "expected Some(RouteObservation) while evidence is fresh");
            return Ok(());
        };
        prop_assert_eq!(obs.observer.as_str(), "peer-a");
        prop_assert_eq!(obs.scope.as_str(), scope.as_str());
        prop_assert_eq!(obs.observed_at, recv_at);
        prop_assert_eq!(obs.expires_at, expected_expiry);
        prop_assert_eq!(obs.links.get("peer-b"), Some(&LinkStatus::Reachable));

        prop_assert!(prober.evidence("peer-b", expected_expiry).is_none());
        prop_assert_eq!(prober.fresh_evidence_count(expected_expiry), 0);
        prop_assert!(prober.observation(expected_expiry).is_none());
    }

    #[test]
    fn prop_jitter_next_due_schedule_matches_nonce_formula(
        me_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        now in 0u64..1_000_000u64,
        interval in 0u64..100_000u64,
        jitter in prop_oneof![Just(0u64), 1u64..100_000u64, Just(u64::MAX)],
        timeout in 1u64..1_000u64,
        ttl in 1u64..1_000u64,
    ) {
        let me_key = signing_key_from_seed(me_seed);
        let peer_key = signing_key_from_seed(peer_seed);
        let cfg = ProbeConfig {
            interval,
            jitter,
            timeout,
            ttl,
        };
        let peers = single_peer_map("peer-b", &peer_key);
        let Ok(mut prober) = Prober::new(
            "peer-a".to_owned(),
            me_key.clone(),
            "scope".to_owned(),
            cfg,
            peers,
            now,
        ) else {
            prop_assert!(false, "valid config must construct Prober");
            return Ok(());
        };

        let Ok(req) = prober.start("peer-b", nonce, now) else {
            prop_assert!(false, "start must succeed");
            return Ok(());
        };
        // While in flight, peer is never due regardless of time.
        prop_assert!(prober.due(u64::MAX).is_empty());

        let Ok(resp) = respond(&peer_key, "peer-b", &req, &me_key.verifying_key(), now) else {
            prop_assert!(false, "respond at sent_at must succeed");
            return Ok(());
        };
        prop_assert_eq!(prober.receive(&resp, now), Ok(()));

        let mut head = [0u8; 8];
        head.copy_from_slice(&nonce[..8]);
        let expected_jitter = u64::from_be_bytes(head) % jitter.saturating_add(1);
        let expected_next_due = now
            .saturating_add(interval)
            .saturating_add(expected_jitter);

        if expected_next_due > 0 {
            prop_assert!(prober.due(expected_next_due - 1).is_empty());
        }
        prop_assert_eq!(prober.due(expected_next_due), vec!["peer-b".to_owned()]);
    }

    #[test]
    fn prop_respond_error_precedence(
        me_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        wrong_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        now in 0u64..1_000_000u64,
        timeout in 1u64..10_000u64,
        late_extra in 0u64..10_000u64,
    ) {
        let me_key = signing_key_from_seed(me_seed);
        let peer_key = signing_key_from_seed(peer_seed);
        let wrong_key = signing_key_from_seed(wrong_seed);
        let cfg = ProbeConfig {
            interval: 30,
            jitter: 5,
            timeout,
            ttl: 60,
        };
        let peers = single_peer_map("peer-b", &peer_key);
        let Ok(mut prober) = Prober::new(
            "peer-a".to_owned(),
            me_key.clone(),
            "scope".to_owned(),
            cfg,
            peers,
            now,
        ) else {
            prop_assert!(false, "valid config must construct Prober");
            return Ok(());
        };
        let Ok(req) = prober.start("peer-b", nonce, now) else {
            prop_assert!(false, "start must succeed");
            return Ok(());
        };

        let expired_time = req.expires_at.saturating_add(late_extra);

        // 1. NotForMe beats BadSignature and Expired.
        let mut bad_sig_req = req.clone();
        bad_sig_req.signature[0] ^= 0x01;
        prop_assert_eq!(
            respond(&peer_key, "peer-c", &bad_sig_req, &me_key.verifying_key(), expired_time),
            Err(RespondError::NotForMe)
        );

        // 2. BadSignature beats Expired.
        prop_assert_eq!(
            respond(&peer_key, "peer-b", &bad_sig_req, &me_key.verifying_key(), expired_time),
            Err(RespondError::BadSignature)
        );
        if wrong_key.verifying_key() != me_key.verifying_key() {
            prop_assert_eq!(
                respond(&peer_key, "peer-b", &req, &wrong_key.verifying_key(), now),
                Err(RespondError::BadSignature)
            );
        }

        // 3. Valid signature at or after expires_at returns Expired.
        prop_assert_eq!(
            respond(&peer_key, "peer-b", &req, &me_key.verifying_key(), expired_time),
            Err(RespondError::Expired)
        );
    }

    #[test]
    fn prop_receive_refusals_preserve_in_flight_and_evidence(
        me_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        now in 10u64..1_000_000u64,
        timeout in 5u64..10_000u64,
        ttl in 1u64..10_000u64,
    ) {
        let me_key = signing_key_from_seed(me_seed);
        let peer_key = signing_key_from_seed(peer_seed);
        let cfg = ProbeConfig {
            interval: 30,
            jitter: 5,
            timeout,
            ttl,
        };
        let peers = single_peer_map("peer-b", &peer_key);
        let Ok(mut prober) = Prober::new(
            "peer-a".to_owned(),
            me_key.clone(),
            "scope-a".to_owned(),
            cfg,
            peers,
            now,
        ) else {
            prop_assert!(false, "valid config must construct Prober");
            return Ok(());
        };
        let Ok(req) = prober.start("peer-b", nonce, now) else {
            prop_assert!(false, "start must succeed");
            return Ok(());
        };
        let Ok(valid_resp) = respond(&peer_key, "peer-b", &req, &me_key.verifying_key(), now + 1) else {
            prop_assert!(false, "respond must succeed");
            return Ok(());
        };

        let mut wrong_responder = valid_resp.clone();
        wrong_responder.responder = "peer-z".to_owned();
        prop_assert_eq!(prober.receive(&wrong_responder, now + 2), Err(ProbeError::Unsolicited));

        let mut wrong_prober = valid_resp.clone();
        wrong_prober.prober = "peer-x".to_owned();
        prop_assert_eq!(prober.receive(&wrong_prober, now + 2), Err(ProbeError::WrongProber));

        let mut wrong_scope = valid_resp.clone();
        wrong_scope.scope = "scope-b".to_owned();
        prop_assert_eq!(prober.receive(&wrong_scope, now + 2), Err(ProbeError::WrongScope));

        let mut wrong_nonce = valid_resp.clone();
        wrong_nonce.nonce[0] ^= 0xFF;
        prop_assert_eq!(prober.receive(&wrong_nonce, now + 2), Err(ProbeError::WrongNonce));

        let mut wrong_req = valid_resp.clone();
        wrong_req.request_digest[0] ^= 0xFF;
        prop_assert_eq!(prober.receive(&wrong_req, now + 2), Err(ProbeError::WrongRequest));

        // Late beats BadTime and BadSignature.
        let mut bad_time_and_sig = valid_resp.clone();
        bad_time_and_sig.responded_at = now - 1;
        bad_time_and_sig.signature[0] ^= 0x01;
        prop_assert_eq!(prober.receive(&bad_time_and_sig, req.expires_at), Err(ProbeError::Late));

        // BadTime: responded_at < sent_at and responded_at > now.
        let mut early_resp = valid_resp.clone();
        early_resp.responded_at = now - 1;
        prop_assert_eq!(prober.receive(&early_resp, now + 2), Err(ProbeError::BadTime));

        let mut future_resp = valid_resp.clone();
        future_resp.responded_at = now + 3;
        prop_assert_eq!(prober.receive(&future_resp, now + 2), Err(ProbeError::BadTime));

        // BadSignature.
        let mut bad_sig = valid_resp.clone();
        bad_sig.signature[0] ^= 0x01;
        prop_assert_eq!(prober.receive(&bad_sig, now + 2), Err(ProbeError::BadSignature));

        // All refusals must leave state untouched so the valid response still succeeds.
        prop_assert!(prober.in_flight("peer-b"));
        prop_assert_eq!(prober.in_flight_count(), 1);
        prop_assert!(prober.evidence("peer-b", now + 2).is_none());
        prop_assert_eq!(prober.receive(&valid_resp, now + 2), Ok(()));
        prop_assert!(!prober.in_flight("peer-b"));
    }

    #[test]
    fn prop_expire_orders_peers_and_records_unreachable_evidence(
        me_seed in any::<[u8; 32]>(),
        b_seed in any::<[u8; 32]>(),
        c_seed in any::<[u8; 32]>(),
        d_seed in any::<[u8; 32]>(),
        nonce_b in any::<[u8; 32]>(),
        nonce_c in any::<[u8; 32]>(),
        nonce_d in any::<[u8; 32]>(),
        t0 in 0u64..100_000u64,
        timeout in 5u64..500u64,
        ttl in 10u64..500u64,
    ) {
        let me_key = signing_key_from_seed(me_seed);
        let b_key = signing_key_from_seed(b_seed);
        let c_key = signing_key_from_seed(c_seed);
        let d_key = signing_key_from_seed(d_seed);
        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), b_key.verifying_key());
        peers.insert("peer-c".to_owned(), c_key.verifying_key());
        peers.insert("peer-d".to_owned(), d_key.verifying_key());

        let cfg = ProbeConfig {
            interval: 60,
            jitter: 10,
            timeout,
            ttl,
        };
        let Ok(mut prober) = Prober::new(
            "peer-a".to_owned(),
            me_key,
            "scope".to_owned(),
            cfg,
            peers,
            t0,
        ) else {
            prop_assert!(false, "valid config must construct Prober");
            return Ok(());
        };

        // Start peer-d and peer-b at t0, peer-c later at t0 + 2.
        let Ok(req_d) = prober.start("peer-d", nonce_d, t0) else {
            prop_assert!(false, "start peer-d must succeed");
            return Ok(());
        };
        let Ok(req_b) = prober.start("peer-b", nonce_b, t0) else {
            prop_assert!(false, "start peer-b must succeed");
            return Ok(());
        };
        let Ok(_) = prober.start("peer-c", nonce_c, t0 + 2) else {
            prop_assert!(false, "start peer-c must succeed");
            return Ok(());
        };

        // Expire at t0 + timeout: peer-b and peer-d time out, peer-c stays in flight.
        let expired = prober.expire(t0 + timeout);
        prop_assert_eq!(expired, vec!["peer-b".to_owned(), "peer-d".to_owned()]);
        prop_assert!(!prober.in_flight("peer-b"));
        prop_assert!(!prober.in_flight("peer-d"));
        prop_assert!(prober.in_flight("peer-c"));
        prop_assert_eq!(prober.in_flight_count(), 1);

        let expected_b = Evidence {
            status: LinkStatus::Unreachable,
            observed_at: req_b.expires_at,
            expires_at: req_b.expires_at.saturating_add(ttl),
        };
        let expected_d = Evidence {
            status: LinkStatus::Unreachable,
            observed_at: req_d.expires_at,
            expires_at: req_d.expires_at.saturating_add(ttl),
        };
        prop_assert_eq!(prober.evidence("peer-b", t0 + timeout), Some(expected_b));
        prop_assert_eq!(prober.evidence("peer-d", t0 + timeout), Some(expected_d));
        prop_assert!(prober.evidence("peer-c", t0 + timeout).is_none());
    }

    #[test]
    fn prop_observation_expires_at_tracks_minimum_fresh_evidence(
        me_seed in any::<[u8; 32]>(),
        b_seed in any::<[u8; 32]>(),
        c_seed in any::<[u8; 32]>(),
        nonce_b in any::<[u8; 32]>(),
        nonce_c in any::<[u8; 32]>(),
        t0 in 0u64..100_000u64,
        gap in 1u64..50u64,
        ttl in 60u64..500u64,
    ) {
        let me_key = signing_key_from_seed(me_seed);
        let b_key = signing_key_from_seed(b_seed);
        let c_key = signing_key_from_seed(c_seed);
        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), b_key.verifying_key());
        peers.insert("peer-c".to_owned(), c_key.verifying_key());

        let cfg = ProbeConfig {
            interval: 100,
            jitter: 0,
            timeout: 20,
            ttl,
        };
        let Ok(mut prober) = Prober::new(
            "peer-a".to_owned(),
            me_key.clone(),
            "scope".to_owned(),
            cfg,
            peers,
            t0,
        ) else {
            prop_assert!(false, "valid config must construct Prober");
            return Ok(());
        };

        let Ok(req_b) = prober.start("peer-b", nonce_b, t0) else {
            prop_assert!(false, "start peer-b");
            return Ok(());
        };
        let Ok(resp_b) = respond(&b_key, "peer-b", &req_b, &me_key.verifying_key(), t0) else {
            prop_assert!(false, "respond peer-b");
            return Ok(());
        };
        prop_assert_eq!(prober.receive(&resp_b, t0), Ok(()));

        let t1 = t0 + gap;
        let Ok(req_c) = prober.start("peer-c", nonce_c, t1) else {
            prop_assert!(false, "start peer-c");
            return Ok(());
        };
        let Ok(resp_c) = respond(&c_key, "peer-c", &req_c, &me_key.verifying_key(), t1) else {
            prop_assert!(false, "respond peer-c");
            return Ok(());
        };
        prop_assert_eq!(prober.receive(&resp_c, t1), Ok(()));

        let exp_b = t0 + ttl;
        let exp_c = t1 + ttl;

        let Some(obs_both) = prober.observation(t1) else {
            prop_assert!(false, "both links fresh at t1");
            return Ok(());
        };
        prop_assert_eq!(obs_both.expires_at, exp_b);
        prop_assert_eq!(obs_both.links.len(), 2);

        let Some(obs_only_c) = prober.observation(exp_b) else {
            prop_assert!(false, "peer-c still fresh at exp_b");
            return Ok(());
        };
        prop_assert_eq!(obs_only_c.expires_at, exp_c);
        prop_assert_eq!(obs_only_c.links.len(), 1);
        prop_assert_eq!(obs_only_c.links.get("peer-c"), Some(&LinkStatus::Reachable));

        prop_assert!(prober.observation(exp_c).is_none());
    }

    #[test]
    fn prop_disable_and_enable_rollback_clears_state_but_keeps_peers(
        me_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        now in 1u64..100_000u64,
        resume_at in 1u64..100_000u64,
    ) {
        let me_key = signing_key_from_seed(me_seed);
        let peer_key = signing_key_from_seed(peer_seed);
        let cfg = ProbeConfig {
            interval: 30,
            jitter: 5,
            timeout: 10,
            ttl: 60,
        };
        let peers = single_peer_map("peer-b", &peer_key);
        let Ok(mut prober) = Prober::new(
            "peer-a".to_owned(),
            me_key,
            "scope".to_owned(),
            cfg,
            peers,
            now,
        ) else {
            prop_assert!(false, "valid config must construct Prober");
            return Ok(());
        };

        let Ok(_) = prober.start("peer-b", nonce, now) else {
            prop_assert!(false, "start must succeed");
            return Ok(());
        };
        prober.disable();

        prop_assert!(!prober.is_enabled());
        prop_assert_eq!(prober.peer_count(), 1);
        prop_assert_eq!(prober.in_flight_count(), 0);
        prop_assert!(!prober.in_flight("peer-b"));
        prop_assert_eq!(prober.fresh_evidence_count(now), 0);
        prop_assert!(prober.due(u64::MAX).is_empty());
        prop_assert!(prober.observation(now).is_none());
        prop_assert_eq!(prober.start("peer-b", nonce, now), Err(ProbeError::Disabled));

        prober.enable(resume_at);
        prop_assert!(prober.is_enabled());
        prop_assert!(prober.due(resume_at - 1).is_empty());
        prop_assert_eq!(prober.due(resume_at), vec!["peer-b".to_owned()]);
    }
}

proptest! {
    #[test]
    fn prop_evidence_freshness_and_remaining_ttl_invariants(
        observed_at in any::<u64>(),
        expires_at in any::<u64>(),
        now in any::<u64>(),
        reachable in any::<bool>(),
    ) {
        let ev = Evidence {
            status: if reachable {
                LinkStatus::Reachable
            } else {
                LinkStatus::Unreachable
            },
            observed_at,
            expires_at,
        };
        let fresh = ev.is_fresh(now);
        let rem = ev.remaining_ttl(now);
        prop_assert_eq!(fresh, now < expires_at);
        prop_assert_eq!(rem, expires_at.saturating_sub(now));
        prop_assert_eq!(fresh, rem > 0);
    }

    #[test]
    fn prop_u64_max_timestamp_boundary_saturates_without_panic(
        me_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        timeout in 1u64..1000u64,
        ttl in 1u64..1000u64,
    ) {
        let me_key = signing_key_from_seed(me_seed);
        let peer_key = signing_key_from_seed(peer_seed);
        let cfg = ProbeConfig {
            interval: 30,
            jitter: u64::MAX,
            timeout,
            ttl,
        };
        let peers = single_peer_map("peer-b", &peer_key);
        let Ok(mut prober) = Prober::new(
            "peer-a".to_owned(),
            me_key.clone(),
            "scope".to_owned(),
            cfg,
            peers,
            u64::MAX,
        ) else {
            prop_assert!(false, "valid config at u64::MAX must succeed");
            return Ok(());
        };

        let Ok(req) = prober.start("peer-b", nonce, u64::MAX) else {
            prop_assert!(false, "start at u64::MAX must succeed");
            return Ok(());
        };
        prop_assert_eq!(req.expires_at, u64::MAX);
        prop_assert_eq!(
            respond(&peer_key, "peer-b", &req, &me_key.verifying_key(), u64::MAX),
            Err(RespondError::Expired)
        );
        prop_assert_eq!(prober.expire(u64::MAX), vec!["peer-b".to_owned()]);
        prop_assert!(prober.evidence("peer-b", u64::MAX).is_none());
    }
}

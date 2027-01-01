//! Property-based tests for `id_sync::federation::slices::b24_topology_probe` (Refs #10265).
//!
//! Covers nonce-bound topology probe preimage domain separation, length-prefixed
//! encoding injectivity, configuration validation precedence, request/response
//! cryptographic roundtrips, atomic refusal invariants, timeout expiry, partial
//! observation aggregation (S1.78), jitter bounds, and disable/enable rollback.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b23_routing_state::LinkStatus;
use id_sync::federation::slices::b24_topology_probe::{
    ConfigError, Evidence, ProbeConfig, ProbeError, ProbeRequest, ProbeResponse, Prober,
    REQUEST_DOMAIN, RESPONSE_DOMAIN, RespondError, respond,
};
use proptest::prelude::*;

fn make_peer_map(entries: &[(&str, &SigningKey)]) -> BTreeMap<String, ed25519_dalek::VerifyingKey> {
    entries
        .iter()
        .map(|(id, key)| ((*id).to_owned(), key.verifying_key()))
        .collect()
}

fn flip_byte(mut bytes: [u8; 64], idx: usize) -> [u8; 64] {
    bytes[idx % 64] ^= 0x01;
    bytes
}

proptest! {
    #[test]
    fn prop_preimage_domain_separation_and_length_prefix_injectivity(
        prefix in "[a-z0-9]{1,8}",
        mid in "[a-z0-9]{1,8}",
        suffix in "[a-z0-9]{1,8}",
        nonce in any::<[u8; 32]>(),
        sent_at in any::<u64>(),
        expires_at in any::<u64>(),
        sig_byte in any::<u8>(),
        flip_pos in 0usize..64usize,
    ) {
        let mut prober_a = prefix.clone();
        prober_a.push_str(&mid);
        let target_a = suffix.clone();

        let prober_b = prefix;
        let mut target_b = mid;
        target_b.push_str(&suffix);

        let signature = [sig_byte; 64];
        let req_a = ProbeRequest {
            prober: prober_a,
            target: target_a,
            scope: String::from("scope-main"),
            nonce,
            sent_at,
            expires_at,
            signature,
        };
        let req_b = ProbeRequest {
            prober: prober_b,
            target: target_b,
            scope: String::from("scope-main"),
            nonce,
            sent_at,
            expires_at,
            signature,
        };

        let pre_a = req_a.preimage();
        let pre_b = req_b.preimage();
        prop_assert!(pre_a.starts_with(REQUEST_DOMAIN));
        prop_assert!(pre_b.starts_with(REQUEST_DOMAIN));
        prop_assert_ne!(&pre_a, &pre_b);
        prop_assert_ne!(req_a.digest(), req_b.digest());

        let mut req_a_sig_flipped = req_a.clone();
        req_a_sig_flipped.signature = flip_byte(req_a.signature, flip_pos);
        prop_assert_eq!(req_a.preimage(), req_a_sig_flipped.preimage());
        prop_assert_ne!(req_a.digest(), req_a_sig_flipped.digest());

        let resp = ProbeResponse {
            responder: req_a.target.clone(),
            prober: req_a.prober.clone(),
            scope: req_a.scope.clone(),
            nonce,
            request_digest: req_a.digest(),
            responded_at: sent_at,
            signature,
        };
        let resp_pre = resp.preimage();
        prop_assert!(resp_pre.starts_with(RESPONSE_DOMAIN));
        prop_assert_ne!(resp_pre, pre_a);
    }

    #[test]
    fn prop_prober_new_validation_and_self_probe_precedence(
        me_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        interval in any::<u64>(),
        jitter in any::<u64>(),
        timeout in 0u64..16u64,
        ttl in 0u64..16u64,
        now in any::<u64>(),
    ) {
        let me_key = SigningKey::from_bytes(&me_seed);
        let peer_key = SigningKey::from_bytes(&peer_seed);
        let config = ProbeConfig {
            interval,
            jitter,
            timeout,
            ttl,
        };

        // Self-probe takes precedence even when timeout or ttl is zero.
        let self_peers = make_peer_map(&[("node-self", &me_key), ("node-peer", &peer_key)]);
        let self_res = Prober::new(
            String::from("node-self"),
            me_key.clone(),
            String::from("scope-a"),
            config,
            self_peers,
            now,
        );
        prop_assert_eq!(self_res.err(), Some(ConfigError::SelfProbe));

        let peers = make_peer_map(&[("node-peer", &peer_key)]);
        let res = Prober::new(
            String::from("node-self"),
            me_key,
            String::from("scope-a"),
            config,
            peers,
            now,
        );
        if timeout == 0 || ttl == 0 {
            prop_assert_eq!(res.err(), Some(ConfigError::ZeroDuration));
        } else {
            prop_assert!(res.is_ok());
            if let Ok(prober) = res {
                prop_assert!(prober.is_enabled());
                prop_assert_eq!(prober.peer_count(), 1);
                prop_assert_eq!(prober.in_flight_count(), 0);
                prop_assert_eq!(prober.fresh_evidence_count(now), 0);
                prop_assert_eq!(prober.observation(now), None);
                prop_assert_eq!(prober.due(now), vec![String::from("node-peer")]);
            }
        }
    }

    #[test]
    fn prop_roundtrip_probe_respond_receive_evidence_and_replay_rejection(
        prober_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        sent_at in 0u64..1_000_000_000u64,
        interval in 0u64..10_000u64,
        jitter in 0u64..10_000u64,
        timeout in 2u64..10_000u64,
        ttl in 1u64..100_000u64,
        resp_delta_raw in 0u64..10_000u64,
        recv_extra_raw in 0u64..10_000u64,
    ) {
        let prober_key = SigningKey::from_bytes(&prober_seed);
        let peer_key = SigningKey::from_bytes(&peer_seed);
        let peers = make_peer_map(&[("peer-1", &peer_key)]);
        let config = ProbeConfig {
            interval,
            jitter,
            timeout,
            ttl,
        };
        let Ok(mut prober) = Prober::new(
            String::from("prober-1"),
            prober_key.clone(),
            String::from("scope-1"),
            config,
            peers,
            sent_at,
        ) else {
            prop_assert!(false, "valid config must construct Prober");
            return Ok(());
        };

        let Ok(req) = prober.start("peer-1", nonce, sent_at) else {
            prop_assert!(false, "start must succeed for configured peer");
            return Ok(());
        };
        prop_assert_eq!(req.sent_at, sent_at);
        prop_assert_eq!(req.expires_at, sent_at.saturating_add(timeout));
        prop_assert!(prober.in_flight("peer-1"));
        prop_assert_eq!(prober.in_flight_count(), 1);
        prop_assert_eq!(prober.start("peer-1", nonce, sent_at), Err(ProbeError::InFlight));
        prop_assert_eq!(prober.start("unknown-peer", nonce, sent_at), Err(ProbeError::UnknownPeer));

        let resp_delta = resp_delta_raw % timeout;
        let resp_at = sent_at.saturating_add(resp_delta);
        let recv_span = timeout.saturating_sub(resp_delta);
        let recv_at = resp_at.saturating_add(recv_extra_raw % recv_span);

        let Ok(resp) = respond(&peer_key, "peer-1", &req, &prober_key.verifying_key(), resp_at) else {
            prop_assert!(false, "valid request before timeout must receive a response");
            return Ok(());
        };
        prop_assert_eq!(resp.request_digest, req.digest());
        prop_assert_eq!(resp.nonce, nonce);
        prop_assert_eq!(resp.responded_at, resp_at);

        prop_assert_eq!(prober.receive(&resp, recv_at), Ok(()));
        prop_assert!(!prober.in_flight("peer-1"));
        prop_assert_eq!(prober.in_flight_count(), 0);

        let expected_ev = Evidence {
            status: LinkStatus::Reachable,
            observed_at: recv_at,
            expires_at: recv_at.saturating_add(ttl),
        };
        prop_assert_eq!(prober.evidence("peer-1", recv_at), Some(expected_ev));
        prop_assert!(expected_ev.is_fresh(recv_at));
        prop_assert_eq!(expected_ev.remaining_ttl(recv_at), ttl);
        prop_assert!(!expected_ev.is_fresh(expected_ev.expires_at));
        prop_assert_eq!(expected_ev.remaining_ttl(expected_ev.expires_at), 0);
        prop_assert_eq!(prober.evidence("peer-1", expected_ev.expires_at), None);
        prop_assert_eq!(prober.fresh_evidence_count(recv_at), 1);
        prop_assert_eq!(prober.fresh_evidence_count(expected_ev.expires_at), 0);

        let Some(obs) = prober.observation(recv_at) else {
            prop_assert!(false, "fresh evidence must yield a RouteObservation");
            return Ok(());
        };
        prop_assert_eq!(obs.observer, "prober-1");
        prop_assert_eq!(obs.scope, "scope-1");
        prop_assert_eq!(obs.observed_at, recv_at);
        prop_assert_eq!(obs.expires_at, expected_ev.expires_at);
        prop_assert_eq!(obs.links.get("peer-1"), Some(&LinkStatus::Reachable));
        prop_assert_eq!(prober.observation(expected_ev.expires_at), None);

        // Replaying the accepted response must be rejected as unsolicited without mutating evidence.
        prop_assert_eq!(prober.receive(&resp, recv_at), Err(ProbeError::Unsolicited));
        prop_assert_eq!(prober.evidence("peer-1", recv_at), Some(expected_ev));
    }

    #[test]
    fn prop_respond_error_precedence_and_validation(
        prober_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        sent_at in 0u64..1_000_000_000u64,
        timeout in 1u64..10_000u64,
        extra_late in 0u64..10_000u64,
        flip_pos in 0usize..64usize,
    ) {
        let prober_key = SigningKey::from_bytes(&prober_seed);
        let mut wrong_prober_seed = prober_seed;
        wrong_prober_seed[0] ^= 0xFF;
        let wrong_prober_key = SigningKey::from_bytes(&wrong_prober_seed);
        let peer_key = SigningKey::from_bytes(&peer_seed);

        let peers = make_peer_map(&[("peer-target", &peer_key)]);
        let config = ProbeConfig {
            interval: 30,
            jitter: 5,
            timeout,
            ttl: 60,
        };
        let Ok(mut prober) = Prober::new(
            String::from("prober-a"),
            prober_key.clone(),
            String::from("scope-x"),
            config,
            peers,
            sent_at,
        ) else {
            prop_assert!(false, "valid config must construct Prober");
            return Ok(());
        };
        let Ok(req) = prober.start("peer-target", nonce, sent_at) else {
            prop_assert!(false, "start must succeed");
            return Ok(());
        };

        let mut bad_sig_req = req.clone();
        bad_sig_req.signature = flip_byte(req.signature, flip_pos);

        // Wrong target takes precedence over bad signature and expiry.
        let expired_now = req.expires_at.saturating_add(extra_late);
        prop_assert_eq!(
            respond(&peer_key, "other-peer", &bad_sig_req, &prober_key.verifying_key(), expired_now),
            Err(RespondError::NotForMe)
        );

        // Bad signature takes precedence over expiry.
        prop_assert_eq!(
            respond(&peer_key, "peer-target", &bad_sig_req, &prober_key.verifying_key(), expired_now),
            Err(RespondError::BadSignature)
        );
        prop_assert_eq!(
            respond(&peer_key, "peer-target", &req, &wrong_prober_key.verifying_key(), sent_at),
            Err(RespondError::BadSignature)
        );

        // Valid signature at or after expires_at returns Expired.
        prop_assert_eq!(
            respond(&peer_key, "peer-target", &req, &prober_key.verifying_key(), expired_now),
            Err(RespondError::Expired)
        );
    }

    #[test]
    fn prop_receive_refusals_are_atomic_and_preserve_in_flight(
        prober_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        sent_at in 1u64..1_000_000_000u64,
        timeout in 2u64..10_000u64,
        ttl in 1u64..10_000u64,
        flip_pos in 0usize..64usize,
    ) {
        let prober_key = SigningKey::from_bytes(&prober_seed);
        let peer_key = SigningKey::from_bytes(&peer_seed);
        let mut wrong_peer_seed = peer_seed;
        wrong_peer_seed[0] ^= 0xFF;
        let wrong_peer_key = SigningKey::from_bytes(&wrong_peer_seed);

        let peers = make_peer_map(&[("peer-1", &peer_key)]);
        let config = ProbeConfig {
            interval: 30,
            jitter: 5,
            timeout,
            ttl,
        };
        let Ok(mut prober) = Prober::new(
            String::from("prober-1"),
            prober_key.clone(),
            String::from("scope-1"),
            config,
            peers,
            sent_at,
        ) else {
            prop_assert!(false, "valid config must construct Prober");
            return Ok(());
        };
        let Ok(req) = prober.start("peer-1", nonce, sent_at) else {
            prop_assert!(false, "start must succeed");
            return Ok(());
        };
        let Ok(valid_resp) = respond(&peer_key, "peer-1", &req, &prober_key.verifying_key(), sent_at) else {
            prop_assert!(false, "respond must succeed");
            return Ok(());
        };

        let mut wrong_prober = valid_resp.clone();
        wrong_prober.prober = String::from("other-prober");
        prop_assert_eq!(prober.receive(&wrong_prober, sent_at), Err(ProbeError::WrongProber));

        let mut wrong_scope = valid_resp.clone();
        wrong_scope.scope = String::from("other-scope");
        prop_assert_eq!(prober.receive(&wrong_scope, sent_at), Err(ProbeError::WrongScope));

        let mut wrong_nonce = valid_resp.clone();
        wrong_nonce.nonce[0] ^= 0x01;
        prop_assert_eq!(prober.receive(&wrong_nonce, sent_at), Err(ProbeError::WrongNonce));

        let mut wrong_req = valid_resp.clone();
        wrong_req.request_digest[0] ^= 0x01;
        prop_assert_eq!(prober.receive(&wrong_req, sent_at), Err(ProbeError::WrongRequest));

        prop_assert_eq!(prober.receive(&valid_resp, req.expires_at), Err(ProbeError::Late));

        // Lagging responder clock: respond() accepts now < sent_at, but receive() rejects BadTime.
        let Ok(lagging_resp) = respond(&peer_key, "peer-1", &req, &prober_key.verifying_key(), sent_at - 1) else {
            prop_assert!(false, "respond does not require now >= sent_at");
            return Ok(());
        };
        prop_assert_eq!(prober.receive(&lagging_resp, sent_at), Err(ProbeError::BadTime));

        // Future responder clock: responded_at > now rejected as BadTime.
        let Ok(future_resp) = respond(&peer_key, "peer-1", &req, &prober_key.verifying_key(), sent_at + 1) else {
            prop_assert!(false, "respond before expires_at must succeed");
            return Ok(());
        };
        prop_assert_eq!(prober.receive(&future_resp, sent_at), Err(ProbeError::BadTime));

        let mut bad_sig = valid_resp.clone();
        bad_sig.signature = flip_byte(valid_resp.signature, flip_pos);
        prop_assert_eq!(prober.receive(&bad_sig, sent_at), Err(ProbeError::BadSignature));

        let mut wrong_signer = valid_resp.clone();
        wrong_signer.signature = wrong_peer_key.sign(&wrong_signer.preimage()).to_bytes();
        prop_assert_eq!(prober.receive(&wrong_signer, sent_at), Err(ProbeError::BadSignature));

        // Every refusal above must leave in_flight and evidence completely unchanged.
        prop_assert!(prober.in_flight("peer-1"));
        prop_assert_eq!(prober.in_flight_count(), 1);
        prop_assert_eq!(prober.evidence("peer-1", sent_at), None);
        prop_assert_eq!(prober.receive(&valid_resp, sent_at), Ok(()));
    }

    #[test]
    fn prop_expire_marks_only_timed_out_peers_unreachable(
        prober_seed in any::<[u8; 32]>(),
        peer_a_seed in any::<[u8; 32]>(),
        peer_b_seed in any::<[u8; 32]>(),
        nonce_a in any::<[u8; 32]>(),
        nonce_b in any::<[u8; 32]>(),
        t0 in 0u64..1_000_000_000u64,
        stagger in 1u64..1_000u64,
        timeout in 2u64..1_000u64,
        ttl in 1u64..10_000u64,
    ) {
        let prober_key = SigningKey::from_bytes(&prober_seed);
        let peer_a_key = SigningKey::from_bytes(&peer_a_seed);
        let peer_b_key = SigningKey::from_bytes(&peer_b_seed);
        let peers = make_peer_map(&[("peer-a", &peer_a_key), ("peer-b", &peer_b_key)]);
        let config = ProbeConfig {
            interval: 30,
            jitter: 5,
            timeout,
            ttl,
        };
        let Ok(mut prober) = Prober::new(
            String::from("prober-1"),
            prober_key,
            String::from("scope-1"),
            config,
            peers,
            t0,
        ) else {
            prop_assert!(false, "valid config must construct Prober");
            return Ok(());
        };

        let Ok(req_a) = prober.start("peer-a", nonce_a, t0) else {
            prop_assert!(false, "start peer-a must succeed");
            return Ok(());
        };
        let t1 = t0.saturating_add(stagger);
        let Ok(req_b) = prober.start("peer-b", nonce_b, t1) else {
            prop_assert!(false, "start peer-b must succeed");
            return Ok(());
        };

        // At req_a.expires_at, peer-a has timed out while peer-b (started later) is still active.
        let expired = prober.expire(req_a.expires_at);
        prop_assert_eq!(expired, vec![String::from("peer-a")]);
        prop_assert!(!prober.in_flight("peer-a"));
        prop_assert!(prober.in_flight("peer-b"));
        prop_assert_eq!(prober.in_flight_count(), 1);

        let expected_a = Evidence {
            status: LinkStatus::Unreachable,
            observed_at: req_a.expires_at,
            expires_at: req_a.expires_at.saturating_add(ttl),
        };
        prop_assert_eq!(prober.evidence("peer-a", req_a.expires_at), Some(expected_a));
        prop_assert_eq!(prober.evidence("peer-b", req_a.expires_at), None);

        // Expiring peer-b far past its TTL still reports it as timed out, while evidence() is None.
        let far_future = req_b.expires_at.saturating_add(ttl);
        let expired_b = prober.expire(far_future);
        prop_assert_eq!(expired_b, vec![String::from("peer-b")]);
        prop_assert_eq!(prober.in_flight_count(), 0);
        prop_assert_eq!(prober.evidence("peer-b", far_future), None);
    }

    #[test]
    fn prop_observation_expires_at_tracks_minimum_fresh_evidence(
        prober_seed in any::<[u8; 32]>(),
        peer_a_seed in any::<[u8; 32]>(),
        peer_b_seed in any::<[u8; 32]>(),
        nonce_a in any::<[u8; 32]>(),
        nonce_b in any::<[u8; 32]>(),
        t0 in 0u64..1_000_000_000u64,
        gap in 1u64..50u64,
        ttl in 100u64..5_000u64,
    ) {
        let prober_key = SigningKey::from_bytes(&prober_seed);
        let peer_a_key = SigningKey::from_bytes(&peer_a_seed);
        let peer_b_key = SigningKey::from_bytes(&peer_b_seed);
        let peers = make_peer_map(&[("peer-a", &peer_a_key), ("peer-b", &peer_b_key)]);
        let config = ProbeConfig {
            interval: 60,
            jitter: 10,
            timeout: 20,
            ttl,
        };
        let Ok(mut prober) = Prober::new(
            String::from("prober-1"),
            prober_key.clone(),
            String::from("scope-1"),
            config,
            peers,
            t0,
        ) else {
            prop_assert!(false, "valid config must construct Prober");
            return Ok(());
        };

        let Ok(req_a) = prober.start("peer-a", nonce_a, t0) else {
            prop_assert!(false, "start peer-a must succeed");
            return Ok(());
        };
        let Ok(resp_a) = respond(&peer_a_key, "peer-a", &req_a, &prober_key.verifying_key(), t0) else {
            prop_assert!(false, "respond peer-a must succeed");
            return Ok(());
        };
        prop_assert_eq!(prober.receive(&resp_a, t0), Ok(()));

        let t1 = t0.saturating_add(gap);
        let Ok(req_b) = prober.start("peer-b", nonce_b, t1) else {
            prop_assert!(false, "start peer-b must succeed");
            return Ok(());
        };
        let Ok(resp_b) = respond(&peer_b_key, "peer-b", &req_b, &prober_key.verifying_key(), t1) else {
            prop_assert!(false, "respond peer-b must succeed");
            return Ok(());
        };
        prop_assert_eq!(prober.receive(&resp_b, t1), Ok(()));

        let exp_a = t0.saturating_add(ttl);
        let exp_b = t1.saturating_add(ttl);

        // Both pieces of evidence are fresh at t1: observation expires at min(exp_a, exp_b) == exp_a.
        let Some(obs_both) = prober.observation(t1) else {
            prop_assert!(false, "observation with two fresh peers must be Some");
            return Ok(());
        };
        prop_assert_eq!(obs_both.links.len(), 2);
        prop_assert_eq!(obs_both.expires_at, exp_a);

        // At exp_a, peer-a has expired while peer-b remains fresh (partial by design, S1.78).
        let Some(obs_partial) = prober.observation(exp_a) else {
            prop_assert!(false, "observation with one surviving peer must be Some");
            return Ok(());
        };
        prop_assert_eq!(obs_partial.links.len(), 1);
        prop_assert_eq!(obs_partial.links.get("peer-b"), Some(&LinkStatus::Reachable));
        prop_assert_eq!(obs_partial.expires_at, exp_b);

        prop_assert_eq!(prober.observation(exp_b), None);
    }

    #[test]
    fn prop_disable_enable_rollback_and_jitter_saturation(
        prober_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        now in 0u64..1_000_000_000u64,
        interval in 0u64..10_000u64,
        jitter in prop_oneof![0u64..10_000u64, Just(u64::MAX)],
        resume_delta in 1u64..10_000u64,
    ) {
        let prober_key = SigningKey::from_bytes(&prober_seed);
        let peer_key = SigningKey::from_bytes(&peer_seed);
        let peers = make_peer_map(&[("peer-1", &peer_key)]);
        let config = ProbeConfig {
            interval,
            jitter,
            timeout: 10,
            ttl: 60,
        };
        let Ok(mut prober) = Prober::new(
            String::from("prober-1"),
            prober_key,
            String::from("scope-1"),
            config,
            peers,
            now,
        ) else {
            prop_assert!(false, "valid config must construct Prober");
            return Ok(());
        };

        // Starting a probe must never panic even when jitter == u64::MAX.
        let Ok(_req) = prober.start("peer-1", nonce, now) else {
            prop_assert!(false, "start must succeed");
            return Ok(());
        };
        prop_assert_eq!(prober.in_flight_count(), 1);

        // If jitter is bounded, next_due lies within [now + interval, now + interval + jitter].
        if jitter < u64::MAX {
            let max_due = now.saturating_add(interval).saturating_add(jitter);
            let _ = prober.expire(now.saturating_add(10));
            prop_assert_eq!(prober.due(max_due), vec![String::from("peer-1")]);
        }

        prober.disable();
        prop_assert!(!prober.is_enabled());
        prop_assert_eq!(prober.peer_count(), 1);
        prop_assert_eq!(prober.in_flight_count(), 0);
        prop_assert_eq!(prober.fresh_evidence_count(now), 0);
        prop_assert!(prober.due(u64::MAX).is_empty());
        prop_assert_eq!(prober.start("peer-1", nonce, now), Err(ProbeError::Disabled));

        let resume_at = now.saturating_add(resume_delta);
        prober.enable(resume_at);
        prop_assert!(prober.is_enabled());
        prop_assert_eq!(prober.due(resume_at), vec![String::from("peer-1")]);
        prop_assert!(prober.start("peer-1", nonce, resume_at).is_ok());
    }
}

#![forbid(unsafe_code)]
//! Property-based integration tests for `id_sync::federation::slices::b24_topology_probe`.
//!
//! Exercises B24 nonce-bound topology probe preimage injectivity, config
//! validation, evidence freshness/TTL invariants, request/response roundtrips,
//! jitter scheduling bounds, responder/prober refusal isolation, timeout
//! expiration, observation validity windows, and disable/enable rollback.

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b23_routing_state::LinkStatus;
use id_sync::federation::slices::b24_topology_probe::{
    ConfigError, Evidence, ProbeConfig, ProbeError, ProbeRequest, ProbeResponse, Prober,
    REQUEST_DOMAIN, RESPONSE_DOMAIN, RespondError, respond,
};
use proptest::prelude::*;

fn make_single_peer_prober(
    prober_seed: [u8; 32],
    peer_seed: [u8; 32],
    scope: &str,
    config: ProbeConfig,
    now: u64,
) -> Result<(Prober, SigningKey, SigningKey), TestCaseError> {
    let prober_key = SigningKey::from_bytes(&prober_seed);
    let peer_key = SigningKey::from_bytes(&peer_seed);
    let mut peers = BTreeMap::new();
    peers.insert("peer-b".to_owned(), peer_key.verifying_key());
    let prober = Prober::new(
        "peer-a".to_owned(),
        prober_key.clone(),
        scope.to_owned(),
        config,
        peers,
        now,
    )
    .map_err(|err| {
        TestCaseError::fail(format!("unexpected Prober::new error: {}", err.as_str()))
    })?;
    Ok((prober, prober_key, peer_key))
}

proptest! {
    #[test]
    fn prop_request_and_response_preimage_prefix_and_injectivity(
        p1 in "[a-z0-9_-]{0,16}",
        t1 in "[a-z0-9_-]{0,16}",
        s1 in "[a-z0-9_/-]{0,16}",
        p2 in "[a-z0-9_-]{0,16}",
        t2 in "[a-z0-9_-]{0,16}",
        s2 in "[a-z0-9_/-]{0,16}",
        nonce in any::<[u8; 32]>(),
        sent_at in any::<u64>(),
        expires_at in any::<u64>(),
        responded_at in any::<u64>(),
        sig in any::<[u8; 64]>(),
        flip_idx in 0usize..64usize,
    ) {
        let req1 = ProbeRequest {
            prober: p1.clone(),
            target: t1.clone(),
            scope: s1.clone(),
            nonce,
            sent_at,
            expires_at,
            signature: sig,
        };
        let req2 = ProbeRequest {
            prober: p2.clone(),
            target: t2.clone(),
            scope: s2.clone(),
            nonce,
            sent_at,
            expires_at,
            signature: sig,
        };

        let pre1 = req1.preimage();
        prop_assert!(pre1.starts_with(REQUEST_DOMAIN));
        prop_assert_eq!(&pre1, &req1.preimage());

        let pre2 = req2.preimage();
        if (p1.as_str(), t1.as_str(), s1.as_str()) != (p2.as_str(), t2.as_str(), s2.as_str()) {
            prop_assert_ne!(&pre1, &pre2);
            prop_assert_ne!(req1.digest(), req2.digest());
        } else {
            prop_assert_eq!(&pre1, &pre2);
            prop_assert_eq!(req1.digest(), req2.digest());
        }

        let mut flipped = req1.clone();
        if let Some(byte) = flipped.signature.get_mut(flip_idx) {
            *byte ^= 0x01;
        }
        prop_assert_ne!(req1.digest(), flipped.digest());

        let resp1 = ProbeResponse {
            responder: t1,
            prober: p1,
            scope: s1,
            nonce,
            request_digest: req1.digest(),
            responded_at,
            signature: sig,
        };
        let resp_pre = resp1.preimage();
        prop_assert!(resp_pre.starts_with(RESPONSE_DOMAIN));
        prop_assert_eq!(&resp_pre, &resp1.preimage());
    }

    #[test]
    fn prop_config_validation_rejects_self_probe_and_zero_durations(
        prober_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        me in "[a-z]{1,8}",
        interval in 0u64..=10_000u64,
        jitter in 0u64..=10_000u64,
        timeout in 0u64..=5u64,
        ttl in 0u64..=5u64,
        now in 0u64..=1_000_000u64,
    ) {
        let prober_key = SigningKey::from_bytes(&prober_seed);
        let peer_key = SigningKey::from_bytes(&peer_seed);
        let config = ProbeConfig {
            interval,
            jitter,
            timeout,
            ttl,
        };

        let mut self_peers = BTreeMap::new();
        self_peers.insert(me.clone(), peer_key.verifying_key());
        let self_res = Prober::new(
            me.clone(),
            prober_key.clone(),
            "scope".to_owned(),
            config,
            self_peers,
            now,
        );
        prop_assert_eq!(self_res.err(), Some(ConfigError::SelfProbe));

        let mut other_peers = BTreeMap::new();
        let other = format!("{me}-other");
        other_peers.insert(other.clone(), peer_key.verifying_key());
        let res = Prober::new(
            me,
            prober_key,
            "scope".to_owned(),
            config,
            other_peers,
            now,
        );
        if timeout == 0 || ttl == 0 {
            prop_assert_eq!(res.err(), Some(ConfigError::ZeroDuration));
        } else {
            let Ok(prober) = res else {
                return Err(TestCaseError::fail("expected valid Prober::new"));
            };
            prop_assert!(prober.is_enabled());
            prop_assert_eq!(prober.peer_count(), 1);
            prop_assert_eq!(prober.in_flight_count(), 0);
            prop_assert_eq!(prober.fresh_evidence_count(now), 0);
            prop_assert_eq!(prober.observation(now), None);
            prop_assert_eq!(prober.due(now), vec![other]);
        }
    }

    #[test]
    fn prop_evidence_freshness_and_remaining_ttl_invariants(
        observed_at in any::<u64>(),
        expires_at in any::<u64>(),
        now in any::<u64>(),
        reachable in any::<bool>(),
    ) {
        let status = if reachable {
            LinkStatus::Reachable
        } else {
            LinkStatus::Unreachable
        };
        let ev = Evidence {
            status,
            observed_at,
            expires_at,
        };
        prop_assert_eq!(ev.is_fresh(now), now < expires_at);
        prop_assert_eq!(ev.remaining_ttl(now), expires_at.saturating_sub(now));
        prop_assert_eq!(ev.is_fresh(now), ev.remaining_ttl(now) > 0);
    }

    #[test]
    fn prop_start_respond_receive_roundtrip_and_jitter_bounds(
        prober_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        scope in "[a-z0-9_-]{1,16}",
        nonce in any::<[u8; 32]>(),
        interval in 1u64..=5_000u64,
        jitter in 0u64..=5_000u64,
        timeout in 2u64..=5_000u64,
        ttl in 1u64..=5_000u64,
        t0 in 0u64..=1_000_000u64,
        resp_frac in 0u64..=1_000u64,
        recv_frac in 0u64..=1_000u64,
    ) {
        let config = ProbeConfig {
            interval,
            jitter,
            timeout,
            ttl,
        };
        let (mut prober, prober_key, peer_key) =
            make_single_peer_prober(prober_seed, peer_seed, &scope, config, t0)?;

        let Ok(req) = prober.start("peer-b", nonce, t0) else {
            return Err(TestCaseError::fail("expected start to succeed"));
        };
        prop_assert_eq!(req.prober.as_str(), "peer-a");
        prop_assert_eq!(req.target.as_str(), "peer-b");
        prop_assert_eq!(req.scope.as_str(), scope.as_str());
        prop_assert_eq!(req.nonce, nonce);
        prop_assert_eq!(req.sent_at, t0);
        prop_assert_eq!(req.expires_at, t0 + timeout);
        prop_assert!(prober.in_flight("peer-b"));
        prop_assert_eq!(prober.in_flight_count(), 1);
        prop_assert!(prober.due(t0).is_empty());
        prop_assert_eq!(prober.start("peer-b", nonce, t0), Err(ProbeError::InFlight));
        prop_assert_eq!(prober.start("unknown-peer", nonce, t0), Err(ProbeError::UnknownPeer));

        let resp_offset = resp_frac % timeout;
        let t_resp = t0 + resp_offset;
        let rem_window = timeout - resp_offset;
        let recv_delta = recv_frac % rem_window;
        let t_recv = t_resp + recv_delta;

        let Ok(resp) = respond(&peer_key, "peer-b", &req, &prober_key.verifying_key(), t_resp) else {
            return Err(TestCaseError::fail("expected respond to succeed"));
        };
        prop_assert_eq!(prober.receive(&resp, t_recv), Ok(()));
        prop_assert!(!prober.in_flight("peer-b"));
        prop_assert_eq!(prober.in_flight_count(), 0);

        let expected_ev = Evidence {
            status: LinkStatus::Reachable,
            observed_at: t_recv,
            expires_at: t_recv + ttl,
        };
        prop_assert_eq!(prober.evidence("peer-b", t_recv), Some(expected_ev));
        prop_assert_eq!(prober.fresh_evidence_count(t_recv), 1);
        prop_assert_eq!(prober.evidence("peer-b", t_recv + ttl), None);
        prop_assert_eq!(prober.fresh_evidence_count(t_recv + ttl), 0);

        let Some(obs) = prober.observation(t_recv) else {
            return Err(TestCaseError::fail("expected observation to be present"));
        };
        prop_assert_eq!(obs.observer.as_str(), "peer-a");
        prop_assert_eq!(obs.scope.as_str(), scope.as_str());
        prop_assert_eq!(obs.observed_at, t_recv);
        prop_assert_eq!(obs.expires_at, t_recv + ttl);
        prop_assert_eq!(obs.links.get("peer-b"), Some(&LinkStatus::Reachable));
        prop_assert_eq!(prober.observation(t_recv + ttl), None);

        // Next due time must fall within [t0 + interval, t0 + interval + jitter].
        prop_assert!(prober.due(t0 + interval - 1).is_empty());
        prop_assert_eq!(prober.due(t0 + interval + jitter), vec!["peer-b".to_owned()]);
    }

    #[test]
    fn prop_respond_rejects_wrong_target_bad_signature_and_expired(
        prober_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        timeout in 1u64..=1_000u64,
        t0 in 0u64..=1_000_000u64,
        extra_late in 0u64..=1_000u64,
        flip_idx in 0usize..64usize,
    ) {
        let config = ProbeConfig {
            interval: 30,
            jitter: 5,
            timeout,
            ttl: 60,
        };
        let (mut prober, prober_key, peer_key) =
            make_single_peer_prober(prober_seed, peer_seed, "scope-r", config, t0)?;
        let Ok(req) = prober.start("peer-b", nonce, t0) else {
            return Err(TestCaseError::fail("expected start to succeed"));
        };

        prop_assert_eq!(
            respond(&peer_key, "peer-other", &req, &prober_key.verifying_key(), t0),
            Err(RespondError::NotForMe)
        );

        let mut bad_sig_req = req.clone();
        if let Some(byte) = bad_sig_req.signature.get_mut(flip_idx) {
            *byte ^= 0x80;
        }
        prop_assert_eq!(
            respond(&peer_key, "peer-b", &bad_sig_req, &prober_key.verifying_key(), t0),
            Err(RespondError::BadSignature)
        );

        if other_seed != prober_seed {
            let wrong_key = SigningKey::from_bytes(&other_seed);
            prop_assert_eq!(
                respond(&peer_key, "peer-b", &req, &wrong_key.verifying_key(), t0),
                Err(RespondError::BadSignature)
            );
        }

        let expired_now = req.expires_at.saturating_add(extra_late);
        prop_assert_eq!(
            respond(&peer_key, "peer-b", &req, &prober_key.verifying_key(), expired_now),
            Err(RespondError::Expired)
        );
    }

    #[test]
    fn prop_receive_refusals_preserve_state(
        prober_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        t0 in 10u64..=1_000_000u64,
        timeout in 5u64..=1_000u64,
        flip_idx in 0usize..64usize,
    ) {
        let config = ProbeConfig {
            interval: 30,
            jitter: 5,
            timeout,
            ttl: 60,
        };
        let (mut prober, prober_key, peer_key) =
            make_single_peer_prober(prober_seed, peer_seed, "scope-a", config, t0)?;
        let Ok(req) = prober.start("peer-b", nonce, t0) else {
            return Err(TestCaseError::fail("expected start to succeed"));
        };
        let t_resp = t0 + 1;
        let t_recv = t0 + 2;
        let Ok(valid_resp) = respond(&peer_key, "peer-b", &req, &prober_key.verifying_key(), t_resp) else {
            return Err(TestCaseError::fail("expected respond to succeed"));
        };

        let mut unsolicited = valid_resp.clone();
        unsolicited.responder = "peer-z".to_owned();
        prop_assert_eq!(prober.receive(&unsolicited, t_recv), Err(ProbeError::Unsolicited));

        let mut wrong_prober = valid_resp.clone();
        wrong_prober.prober = "peer-other".to_owned();
        prop_assert_eq!(prober.receive(&wrong_prober, t_recv), Err(ProbeError::WrongProber));

        let mut wrong_scope = valid_resp.clone();
        wrong_scope.scope = "scope-b".to_owned();
        prop_assert_eq!(prober.receive(&wrong_scope, t_recv), Err(ProbeError::WrongScope));

        let mut wrong_nonce = valid_resp.clone();
        wrong_nonce.nonce[0] ^= 0xff;
        prop_assert_eq!(prober.receive(&wrong_nonce, t_recv), Err(ProbeError::WrongNonce));

        let mut wrong_req = valid_resp.clone();
        wrong_req.request_digest[0] ^= 0xff;
        prop_assert_eq!(prober.receive(&wrong_req, t_recv), Err(ProbeError::WrongRequest));

        prop_assert_eq!(prober.receive(&valid_resp, req.expires_at), Err(ProbeError::Late));

        let mut early_time = valid_resp.clone();
        early_time.responded_at = t0 - 1;
        prop_assert_eq!(prober.receive(&early_time, t_recv), Err(ProbeError::BadTime));

        let mut future_time = valid_resp.clone();
        future_time.responded_at = t_recv + 1;
        prop_assert_eq!(prober.receive(&future_time, t_recv), Err(ProbeError::BadTime));

        let mut bad_sig = valid_resp.clone();
        if let Some(byte) = bad_sig.signature.get_mut(flip_idx) {
            *byte ^= 0x01;
        }
        prop_assert_eq!(prober.receive(&bad_sig, t_recv), Err(ProbeError::BadSignature));

        // Refusals must change nothing.
        prop_assert!(prober.in_flight("peer-b"));
        prop_assert_eq!(prober.in_flight_count(), 1);
        prop_assert_eq!(prober.evidence("peer-b", t_recv), None);

        // Original valid response still succeeds.
        prop_assert_eq!(prober.receive(&valid_resp, t_recv), Ok(()));
    }

    #[test]
    fn prop_expire_marks_unreachable_and_observation_uses_min_expiry(
        prober_seed in any::<[u8; 32]>(),
        peer_b_seed in any::<[u8; 32]>(),
        peer_c_seed in any::<[u8; 32]>(),
        nonce_b in any::<[u8; 32]>(),
        nonce_c in any::<[u8; 32]>(),
        timeout in 2u64..=1_000u64,
        ttl in 10u64..=5_000u64,
        t0 in 0u64..=1_000_000u64,
    ) {
        let prober_key = SigningKey::from_bytes(&prober_seed);
        let key_b = SigningKey::from_bytes(&peer_b_seed);
        let key_c = SigningKey::from_bytes(&peer_c_seed);
        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), key_b.verifying_key());
        peers.insert("peer-c".to_owned(), key_c.verifying_key());

        let config = ProbeConfig {
            interval: 60,
            jitter: 10,
            timeout,
            ttl,
        };
        let Ok(mut prober) = Prober::new(
            "peer-a".to_owned(),
            prober_key.clone(),
            "scope-m".to_owned(),
            config,
            peers,
            t0,
        ) else {
            return Err(TestCaseError::fail("expected valid Prober::new"));
        };

        let Ok(req_b) = prober.start("peer-b", nonce_b, t0) else {
            return Err(TestCaseError::fail("expected start peer-b"));
        };
        let t_recv_b = t0 + 1;
        let Ok(resp_b) = respond(&key_b, "peer-b", &req_b, &prober_key.verifying_key(), t_recv_b) else {
            return Err(TestCaseError::fail("expected respond peer-b"));
        };
        prop_assert_eq!(prober.receive(&resp_b, t_recv_b), Ok(()));

        let Ok(req_c) = prober.start("peer-c", nonce_c, t0 + 1) else {
            return Err(TestCaseError::fail("expected start peer-c"));
        };
        let t_exp_c = req_c.expires_at;
        prop_assert!(prober.expire(t_exp_c - 1).is_empty());

        let expired = prober.expire(t_exp_c);
        prop_assert_eq!(expired, vec!["peer-c".to_owned()]);
        prop_assert!(!prober.in_flight("peer-c"));

        let ev_c = prober.evidence("peer-c", t_exp_c);
        prop_assert_eq!(
            ev_c,
            Some(Evidence {
                status: LinkStatus::Unreachable,
                observed_at: t_exp_c,
                expires_at: t_exp_c + ttl,
            })
        );

        if t_exp_c < t_recv_b + ttl {
            let Some(obs) = prober.observation(t_exp_c) else {
                return Err(TestCaseError::fail("expected combined observation"));
            };
            prop_assert_eq!(obs.links.get("peer-b"), Some(&LinkStatus::Reachable));
            prop_assert_eq!(obs.links.get("peer-c"), Some(&LinkStatus::Unreachable));
            prop_assert_eq!(obs.expires_at, (t_recv_b + ttl).min(t_exp_c + ttl));
        }
    }

    #[test]
    fn prop_disable_and_enable_rollback_invariants(
        prober_seed in any::<[u8; 32]>(),
        peer_b_seed in any::<[u8; 32]>(),
        peer_c_seed in any::<[u8; 32]>(),
        nonce_b in any::<[u8; 32]>(),
        nonce_c in any::<[u8; 32]>(),
        t0 in 0u64..=1_000_000u64,
        resume_delta in 1u64..=10_000u64,
    ) {
        let prober_key = SigningKey::from_bytes(&prober_seed);
        let key_b = SigningKey::from_bytes(&peer_b_seed);
        let key_c = SigningKey::from_bytes(&peer_c_seed);
        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), key_b.verifying_key());
        peers.insert("peer-c".to_owned(), key_c.verifying_key());

        let config = ProbeConfig {
            interval: 60,
            jitter: 10,
            timeout: 15,
            ttl: 120,
        };
        let Ok(mut prober) = Prober::new(
            "peer-a".to_owned(),
            prober_key.clone(),
            "scope-rb".to_owned(),
            config,
            peers,
            t0,
        ) else {
            return Err(TestCaseError::fail("expected valid Prober::new"));
        };

        let Ok(_) = prober.start("peer-b", nonce_b, t0) else {
            return Err(TestCaseError::fail("expected start peer-b"));
        };
        let Ok(req_c) = prober.start("peer-c", nonce_c, t0) else {
            return Err(TestCaseError::fail("expected start peer-c"));
        };
        let Ok(resp_c) = respond(&key_c, "peer-c", &req_c, &prober_key.verifying_key(), t0 + 1) else {
            return Err(TestCaseError::fail("expected respond peer-c"));
        };
        prop_assert_eq!(prober.receive(&resp_c, t0 + 2), Ok(()));
        prop_assert_eq!(prober.in_flight_count(), 1);
        prop_assert_eq!(prober.fresh_evidence_count(t0 + 2), 1);

        prober.disable();
        prop_assert!(!prober.is_enabled());
        prop_assert_eq!(prober.peer_count(), 2);
        prop_assert_eq!(prober.in_flight_count(), 0);
        prop_assert_eq!(prober.fresh_evidence_count(t0 + 2), 0);
        prop_assert_eq!(prober.observation(t0 + 2), None);
        prop_assert!(prober.due(t0 + 2).is_empty());
        prop_assert_eq!(prober.start("peer-b", nonce_b, t0 + 2), Err(ProbeError::Disabled));

        let resume_at = t0 + resume_delta;
        prober.enable(resume_at);
        prop_assert!(prober.is_enabled());
        prop_assert!(prober.due(resume_at - 1).is_empty());
        prop_assert_eq!(
            prober.due(resume_at),
            vec!["peer-b".to_owned(), "peer-c".to_owned()]
        );
        prop_assert!(prober.start("peer-b", nonce_b, resume_at).is_ok());
    }
}

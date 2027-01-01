//! Property-based tests for `federation::slices::b24_topology_probe` (Refs #10265).
//!
//! Covers probe configuration validation, signed request/response round-trips,
//! atomic refusal invariants across all `ProbeError` and `RespondError` paths,
//! timeout expiration into `LinkStatus::Unreachable`, partial observation TTL
//! minimization, `disable`/`enable` rollback invariants, and preimage domain
//! separation.

use std::collections::BTreeMap;

use ed25519_dalek::{SigningKey, VerifyingKey};
use id_sync::federation::slices::b23_routing_state::LinkStatus;
use id_sync::federation::slices::b24_topology_probe::{
    ConfigError, Evidence, ProbeConfig, ProbeError, Prober, REQUEST_DOMAIN, RESPONSE_DOMAIN,
    RespondError, respond,
};
use proptest::prelude::*;

fn peer_map(entries: &[(&str, VerifyingKey)]) -> BTreeMap<String, VerifyingKey> {
    entries
        .iter()
        .map(|(name, vk)| ((*name).to_owned(), *vk))
        .collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn config_validation_rejects_self_probe_and_zero_durations(
        me_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        interval in any::<u64>(),
        jitter in any::<u64>(),
        timeout in 1u64..10_000,
        ttl in 1u64..10_000,
        now in any::<u64>(),
    ) {
        let me_sk = SigningKey::from_bytes(&me_seed);
        let peer_sk = SigningKey::from_bytes(&peer_seed);

        let valid_cfg = ProbeConfig {
            interval,
            jitter,
            timeout,
            ttl,
        };

        // Including `me` in peers always fails with SelfProbe.
        let self_peers = peer_map(&[("node-a", me_sk.verifying_key())]);
        prop_assert_eq!(
            Prober::new(
                "node-a".to_owned(),
                me_sk.clone(),
                "scope-main".to_owned(),
                valid_cfg,
                self_peers,
                now,
            )
            .err(),
            Some(ConfigError::SelfProbe)
        );

        // Zero timeout or zero ttl fails with ZeroDuration.
        let other_peers = peer_map(&[("node-b", peer_sk.verifying_key())]);
        let zero_timeout = ProbeConfig {
            timeout: 0,
            ..valid_cfg
        };
        prop_assert_eq!(
            Prober::new(
                "node-a".to_owned(),
                me_sk.clone(),
                "scope-main".to_owned(),
                zero_timeout,
                other_peers.clone(),
                now,
            )
            .err(),
            Some(ConfigError::ZeroDuration)
        );

        let zero_ttl = ProbeConfig {
            ttl: 0,
            ..valid_cfg
        };
        prop_assert_eq!(
            Prober::new(
                "node-a".to_owned(),
                me_sk.clone(),
                "scope-main".to_owned(),
                zero_ttl,
                other_peers.clone(),
                now,
            )
            .err(),
            Some(ConfigError::ZeroDuration)
        );

        // Valid config starts enabled with all peers due at `now`.
        let prober = Prober::new(
            "node-a".to_owned(),
            me_sk,
            "scope-main".to_owned(),
            valid_cfg,
            other_peers,
            now,
        );
        prop_assert!(prober.is_ok());
        if let Ok(p) = prober {
            prop_assert!(p.is_enabled());
            prop_assert_eq!(p.peer_count(), 1);
            prop_assert_eq!(p.in_flight_count(), 0);
            prop_assert_eq!(p.fresh_evidence_count(now), 0);
            prop_assert_eq!(p.due(now), vec!["node-b".to_owned()]);
            prop_assert_eq!(p.observation(now), None);
        }
    }

    #[test]
    fn probe_roundtrip_records_reachable_evidence_and_bounded_observation(
        me_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        interval in 1u64..1_000,
        jitter in 0u64..1_000,
        timeout in 2u64..1_000,
        ttl in 1u64..1_000,
        t0 in 0u64..100_000,
        resp_offset_frac in 0u64..100,
    ) {
        let me_sk = SigningKey::from_bytes(&me_seed);
        let peer_sk = SigningKey::from_bytes(&peer_seed);
        let cfg = ProbeConfig {
            interval,
            jitter,
            timeout,
            ttl,
        };
        let peers = peer_map(&[("peer-b", peer_sk.verifying_key())]);
        let Ok(mut prober) = Prober::new(
            "peer-a".to_owned(),
            me_sk.clone(),
            "scope-1".to_owned(),
            cfg,
            peers,
            t0,
        ) else {
            prop_assert!(false, "valid prober config must construct");
            return Ok(());
        };

        let Ok(req) = prober.start("peer-b", nonce, t0) else {
            prop_assert!(false, "start must succeed for configured peer");
            return Ok(());
        };
        prop_assert_eq!(req.prober.as_str(), "peer-a");
        prop_assert_eq!(req.target.as_str(), "peer-b");
        prop_assert_eq!(req.scope.as_str(), "scope-1");
        prop_assert_eq!(req.nonce, nonce);
        prop_assert_eq!(req.sent_at, t0);
        prop_assert_eq!(req.expires_at, t0 + timeout);
        prop_assert!(prober.in_flight("peer-b"));
        prop_assert_eq!(prober.in_flight_count(), 1);
        prop_assert!(prober.due(t0).is_empty());

        // Starting a duplicate probe while one is in flight fails with InFlight.
        prop_assert_eq!(prober.start("peer-b", nonce, t0), Err(ProbeError::InFlight));
        prop_assert_eq!(prober.start("unknown", nonce, t0), Err(ProbeError::UnknownPeer));

        let resp_offset = resp_offset_frac % timeout;
        let t_resp = t0 + resp_offset;
        let Ok(resp) = respond(&peer_sk, "peer-b", &req, &me_sk.verifying_key(), t_resp) else {
            prop_assert!(false, "respond must succeed before expiry");
            return Ok(());
        };
        prop_assert_eq!(resp.request_digest, req.digest());
        prop_assert_eq!(resp.responded_at, t_resp);

        let t_recv = t_resp;
        prop_assert_eq!(prober.receive(&resp, t_recv), Ok(()));
        prop_assert!(!prober.in_flight("peer-b"));
        prop_assert_eq!(prober.in_flight_count(), 0);
        prop_assert_eq!(prober.fresh_evidence_count(t_recv), 1);

        let expected_ev = Evidence {
            status: LinkStatus::Reachable,
            observed_at: t_recv,
            expires_at: t_recv + ttl,
        };
        prop_assert_eq!(prober.evidence("peer-b", t_recv), Some(expected_ev));
        prop_assert!(expected_ev.is_fresh(t_recv));
        prop_assert_eq!(expected_ev.remaining_ttl(t_recv), ttl);

        let obs = prober.observation(t_recv);
        prop_assert!(obs.is_some());
        if let Some(o) = obs {
            prop_assert_eq!(o.observer.as_str(), "peer-a");
            prop_assert_eq!(o.scope.as_str(), "scope-1");
            prop_assert_eq!(o.observed_at, t_recv);
            prop_assert_eq!(o.expires_at, t_recv + ttl);
            prop_assert_eq!(o.links.get("peer-b"), Some(&LinkStatus::Reachable));
        }

        // At exact expiry, evidence and observation vanish.
        let t_expired = t_recv + ttl;
        prop_assert_eq!(prober.evidence("peer-b", t_expired), None);
        prop_assert_eq!(prober.fresh_evidence_count(t_expired), 0);
        prop_assert_eq!(prober.observation(t_expired), None);

        // Next due time lies within [t0 + interval, t0 + interval + jitter].
        let earliest_next = t0 + interval;
        let latest_next = t0 + interval + jitter;
        if earliest_next > 0 {
            prop_assert!(prober.due(earliest_next - 1).is_empty());
        }
        prop_assert_eq!(prober.due(latest_next), vec!["peer-b".to_owned()]);
    }

    #[test]
    fn respond_enforces_target_signature_and_expiry(
        me_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        t0 in 0u64..100_000,
        timeout in 1u64..1_000,
        sig_idx in 0usize..64,
        flip in 1u8..=u8::MAX,
    ) {
        let me_sk = SigningKey::from_bytes(&me_seed);
        let peer_sk = SigningKey::from_bytes(&peer_seed);
        let cfg = ProbeConfig {
            interval: 10,
            jitter: 0,
            timeout,
            ttl: 30,
        };
        let peers = peer_map(&[("peer-b", peer_sk.verifying_key())]);
        let Ok(mut prober) = Prober::new(
            "peer-a".to_owned(),
            me_sk.clone(),
            "scope-1".to_owned(),
            cfg,
            peers,
            t0,
        ) else {
            prop_assert!(false, "valid prober config");
            return Ok(());
        };
        let Ok(req) = prober.start("peer-b", nonce, t0) else {
            prop_assert!(false, "start must succeed");
            return Ok(());
        };

        // Wrong target -> NotForMe.
        prop_assert_eq!(
            respond(&peer_sk, "peer-other", &req, &me_sk.verifying_key(), t0),
            Err(RespondError::NotForMe)
        );

        // Tampered request signature -> BadSignature.
        let mut bad_req = req.clone();
        bad_req.signature[sig_idx] ^= flip;
        prop_assert_eq!(
            respond(&peer_sk, "peer-b", &bad_req, &me_sk.verifying_key(), t0),
            Err(RespondError::BadSignature)
        );

        // Expired at t0 + timeout -> Expired.
        prop_assert_eq!(
            respond(&peer_sk, "peer-b", &req, &me_sk.verifying_key(), t0 + timeout),
            Err(RespondError::Expired)
        );
    }

    #[test]
    fn receive_refusals_are_atomic_and_mutate_nothing(
        me_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        t0 in 10u64..10_000,
        timeout in 5u64..1_000,
        sig_idx in 0usize..64,
        flip in 1u8..=u8::MAX,
    ) {
        let me_sk = SigningKey::from_bytes(&me_seed);
        let peer_sk = SigningKey::from_bytes(&peer_seed);
        let cfg = ProbeConfig {
            interval: 20,
            jitter: 5,
            timeout,
            ttl: 60,
        };
        let peers = peer_map(&[("peer-b", peer_sk.verifying_key())]);
        let Ok(mut prober) = Prober::new(
            "peer-a".to_owned(),
            me_sk.clone(),
            "scope-1".to_owned(),
            cfg,
            peers,
            t0,
        ) else {
            prop_assert!(false, "valid prober config");
            return Ok(());
        };
        let Ok(req) = prober.start("peer-b", nonce, t0) else {
            prop_assert!(false, "start must succeed");
            return Ok(());
        };
        let t_resp = t0 + 1;
        let Ok(valid_resp) = respond(&peer_sk, "peer-b", &req, &me_sk.verifying_key(), t_resp)
        else {
            prop_assert!(false, "respond must succeed");
            return Ok(());
        };

        let mut unsolicited = valid_resp.clone();
        unsolicited.responder = "peer-unknown".to_owned();
        prop_assert_eq!(prober.receive(&unsolicited, t_resp), Err(ProbeError::Unsolicited));

        let mut wrong_prober = valid_resp.clone();
        wrong_prober.prober = "peer-other".to_owned();
        prop_assert_eq!(prober.receive(&wrong_prober, t_resp), Err(ProbeError::WrongProber));

        let mut wrong_scope = valid_resp.clone();
        wrong_scope.scope = "scope-other".to_owned();
        prop_assert_eq!(prober.receive(&wrong_scope, t_resp), Err(ProbeError::WrongScope));

        let mut wrong_nonce = valid_resp.clone();
        wrong_nonce.nonce[0] ^= 1;
        prop_assert_eq!(prober.receive(&wrong_nonce, t_resp), Err(ProbeError::WrongNonce));

        let mut wrong_req = valid_resp.clone();
        wrong_req.request_digest[0] ^= 1;
        prop_assert_eq!(prober.receive(&wrong_req, t_resp), Err(ProbeError::WrongRequest));

        // Late (now >= expires_at).
        prop_assert_eq!(
            prober.receive(&valid_resp, t0 + timeout),
            Err(ProbeError::Late)
        );

        // BadTime: responded_at < sent_at or responded_at > now.
        let mut early_resp = valid_resp.clone();
        early_resp.responded_at = t0 - 1;
        prop_assert_eq!(prober.receive(&early_resp, t_resp), Err(ProbeError::BadTime));

        let mut future_resp = valid_resp.clone();
        future_resp.responded_at = t_resp + 1;
        prop_assert_eq!(prober.receive(&future_resp, t_resp), Err(ProbeError::BadTime));

        // BadSignature.
        let mut bad_sig = valid_resp;
        bad_sig.signature[sig_idx] ^= flip;
        prop_assert_eq!(prober.receive(&bad_sig, t_resp), Err(ProbeError::BadSignature));

        // None of the refusals mutated in-flight or evidence state.
        prop_assert!(prober.in_flight("peer-b"));
        prop_assert_eq!(prober.in_flight_count(), 1);
        prop_assert_eq!(prober.evidence("peer-b", t_resp), None);
    }

    #[test]
    fn expire_marks_timed_out_probes_unreachable_and_observation_takes_min_expiry(
        me_seed in any::<[u8; 32]>(),
        b_seed in any::<[u8; 32]>(),
        c_seed in any::<[u8; 32]>(),
        nonce_b in any::<[u8; 32]>(),
        nonce_c in any::<[u8; 32]>(),
        t0 in 10u64..10_000,
        timeout in 5u64..200,
        ttl in 50u64..500,
    ) {
        let me_sk = SigningKey::from_bytes(&me_seed);
        let b_sk = SigningKey::from_bytes(&b_seed);
        let c_sk = SigningKey::from_bytes(&c_seed);
        // Production evidence() filters entries with now >= expires_at
        // (b24_topology_probe.rs:472-477) and record() sets
        // expires_at = observed_at + ttl (:445-454). peer-b is observed
        // at t0 + 1 and queried at t_exp = t0 + timeout, so its evidence
        // is present only when ttl > timeout; couple ttl to timeout.
        let ttl = timeout + 2 + (ttl % 400);
        let cfg = ProbeConfig {
            interval: 20,
            jitter: 10,
            timeout,
            ttl,
        };
        let peers = peer_map(&[
            ("peer-b", b_sk.verifying_key()),
            ("peer-c", c_sk.verifying_key()),
        ]);
        let Ok(mut prober) = Prober::new(
            "peer-a".to_owned(),
            me_sk.clone(),
            "scope-1".to_owned(),
            cfg,
            peers,
            t0,
        ) else {
            prop_assert!(false, "valid prober config");
            return Ok(());
        };

        let Ok(req_b) = prober.start("peer-b", nonce_b, t0) else {
            prop_assert!(false, "start peer-b");
            return Ok(());
        };
        let Ok(_req_c) = prober.start("peer-c", nonce_c, t0) else {
            prop_assert!(false, "start peer-c");
            return Ok(());
        };

        // peer-b responds at t0 + 1; peer-c times out at t0 + timeout.
        let t_b = t0 + 1;
        let Ok(resp_b) = respond(&b_sk, "peer-b", &req_b, &me_sk.verifying_key(), t_b) else {
            prop_assert!(false, "respond peer-b");
            return Ok(());
        };
        prop_assert_eq!(prober.receive(&resp_b, t_b), Ok(()));

        let t_exp = t0 + timeout;
        let expired = prober.expire(t_exp);
        prop_assert_eq!(expired, vec!["peer-c".to_owned()]);
        prop_assert_eq!(prober.in_flight_count(), 0);

        let ev_b = prober.evidence("peer-b", t_exp);
        let ev_c = prober.evidence("peer-c", t_exp);
        prop_assert!(ev_b.is_some());
        prop_assert!(ev_c.is_some());

        if let (Some(eb), Some(ec)) = (ev_b, ev_c) {
            prop_assert_eq!(eb.status, LinkStatus::Reachable);
            prop_assert_eq!(ec.status, LinkStatus::Unreachable);
            prop_assert_eq!(ec.observed_at, t_exp);
            prop_assert_eq!(ec.expires_at, t_exp + ttl);

            let obs = prober.observation(t_exp);
            prop_assert!(obs.is_some());
            if let Some(o) = obs {
                prop_assert_eq!(o.links.len(), 2);
                prop_assert_eq!(o.links.get("peer-b"), Some(&LinkStatus::Reachable));
                prop_assert_eq!(o.links.get("peer-c"), Some(&LinkStatus::Unreachable));
                prop_assert_eq!(o.expires_at, eb.expires_at.min(ec.expires_at));
            }
        }
    }

    #[test]
    fn disable_enable_rollback_and_preimage_domain_separation(
        me_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        t0 in 10u64..10_000,
        t_re in 10_001u64..20_000,
    ) {
        let me_sk = SigningKey::from_bytes(&me_seed);
        let peer_sk = SigningKey::from_bytes(&peer_seed);
        let cfg = ProbeConfig {
            interval: 20,
            jitter: 5,
            timeout: 10,
            ttl: 60,
        };
        let peers = peer_map(&[("peer-b", peer_sk.verifying_key())]);
        let Ok(mut prober) = Prober::new(
            "peer-a".to_owned(),
            me_sk.clone(),
            "scope-1".to_owned(),
            cfg,
            peers,
            t0,
        ) else {
            prop_assert!(false, "valid prober config");
            return Ok(());
        };

        let Ok(req) = prober.start("peer-b", nonce, t0) else {
            prop_assert!(false, "start must succeed");
            return Ok(());
        };
        let Ok(resp) = respond(&peer_sk, "peer-b", &req, &me_sk.verifying_key(), t0 + 1) else {
            prop_assert!(false, "respond must succeed");
            return Ok(());
        };

        // Preimage domain separation and digest sensitivity.
        prop_assert!(req.preimage().starts_with(REQUEST_DOMAIN));
        prop_assert!(resp.preimage().starts_with(RESPONSE_DOMAIN));
        let mut alt_req = req.clone();
        alt_req.nonce[0] ^= 1;
        prop_assert_ne!(req.digest(), alt_req.digest());
        let mut alt_sig_req = req;
        alt_sig_req.signature[0] ^= 1;
        prop_assert_ne!(alt_sig_req.digest(), resp.request_digest);

        prop_assert_eq!(prober.receive(&resp, t0 + 1), Ok(()));
        prop_assert_eq!(prober.fresh_evidence_count(t0 + 1), 1);

        // Disable clears in-flight & evidence while preserving configured peers.
        prober.disable();
        prop_assert!(!prober.is_enabled());
        prop_assert_eq!(prober.peer_count(), 1);
        prop_assert_eq!(prober.in_flight_count(), 0);
        prop_assert_eq!(prober.fresh_evidence_count(t0 + 1), 0);
        prop_assert_eq!(prober.observation(t0 + 1), None);
        prop_assert!(prober.due(t_re).is_empty());
        prop_assert_eq!(prober.start("peer-b", nonce, t_re), Err(ProbeError::Disabled));

        // Re-enabling makes all configured peers due at t_re.
        prober.enable(t_re);
        prop_assert!(prober.is_enabled());
        prop_assert_eq!(prober.due(t_re), vec!["peer-b".to_owned()]);
    }
}

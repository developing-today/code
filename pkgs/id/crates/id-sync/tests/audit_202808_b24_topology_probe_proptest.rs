//! Property-based audit suite for `id_sync::federation::slices::b24_topology_probe`
//! (Run 136, seed `50dc88761d3299ee`).
//!
//! Covers `Prober::new` config guards, nonce-bound request/response signing and
//! verification, `respond` refusal paths, `receive` state-preservation on refusal,
//! timeout expiration to `LinkStatus::Unreachable`, and `disable`/`enable` rollback.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::{
    b23_routing_state::LinkStatus,
    b24_topology_probe::{
        ConfigError, ProbeConfig, ProbeError, Prober, REQUEST_DOMAIN, RESPONSE_DOMAIN,
        RespondError, respond,
    },
};
use proptest::prelude::*;

fn make_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_prober_config_rejects_self_probe_and_zero_durations(
        seed in 1u8..=200,
        interval in 0u64..=1000,
        jitter in 0u64..=100,
        nonzero in 1u64..=1000,
        now in 0u64..=10_000,
    ) {
        let key = make_key(seed);
        let mut self_peers = BTreeMap::new();
        self_peers.insert("node-a".to_owned(), key.verifying_key());

        let valid_cfg = ProbeConfig {
            interval,
            jitter,
            timeout: nonzero,
            ttl: nonzero,
        };
        prop_assert_eq!(
            Prober::new(
                "node-a".to_owned(),
                key.clone(),
                "scope-1".to_owned(),
                valid_cfg,
                self_peers,
                now,
            )
            .unwrap_err(),
            ConfigError::SelfProbe
        );

        let mut ok_peers = BTreeMap::new();
        ok_peers.insert("node-b".to_owned(), make_key(seed.wrapping_add(1)).verifying_key());

        let zero_timeout = ProbeConfig {
            interval,
            jitter,
            timeout: 0,
            ttl: nonzero,
        };
        prop_assert_eq!(
            Prober::new(
                "node-a".to_owned(),
                key.clone(),
                "scope-1".to_owned(),
                zero_timeout,
                ok_peers.clone(),
                now,
            )
            .unwrap_err(),
            ConfigError::ZeroDuration
        );

        let zero_ttl = ProbeConfig {
            interval,
            jitter,
            timeout: nonzero,
            ttl: 0,
        };
        prop_assert_eq!(
            Prober::new(
                "node-a".to_owned(),
                key,
                "scope-1".to_owned(),
                zero_ttl,
                ok_peers,
                now,
            )
            .unwrap_err(),
            ConfigError::ZeroDuration
        );
    }

    #[test]
    fn prop_valid_probe_roundtrip_updates_evidence_and_observation(
        prober_seed in 1u8..=100,
        peer_seed in 101u8..=200,
        scope in "[a-z0-9-]{1,16}",
        nonce in any::<[u8; 32]>(),
        now in 100u64..=1_000_000,
        timeout in 2u64..=500,
        ttl in 2u64..=5_000,
        interval in 1u64..=1_000,
        jitter in 0u64..=50,
    ) {
        let prober_key = make_key(prober_seed);
        let peer_key = make_key(peer_seed);
        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), peer_key.verifying_key());

        let cfg = ProbeConfig {
            interval,
            jitter,
            timeout,
            ttl,
        };
        let mut prober = Prober::new(
            "peer-a".to_owned(),
            prober_key.clone(),
            scope.clone(),
            cfg,
            peers,
            now,
        )
        .expect("valid prober config");

        prop_assert_eq!(prober.due(now), vec!["peer-b".to_owned()]);

        let req = prober.start("peer-b", nonce, now).expect("start must succeed");
        prop_assert!(req.preimage().starts_with(REQUEST_DOMAIN));
        prop_assert_eq!(req.sent_at, now);
        prop_assert_eq!(req.expires_at, now.saturating_add(timeout));
        prop_assert!(prober.in_flight("peer-b"));
        prop_assert_eq!(prober.start("peer-b", nonce, now), Err(ProbeError::InFlight));

        let resp_time = now.saturating_add(1);
        let resp = respond(
            &peer_key,
            "peer-b",
            &req,
            &prober_key.verifying_key(),
            resp_time,
        )
        .expect("respond must succeed");
        prop_assert!(resp.preimage().starts_with(RESPONSE_DOMAIN));
        prop_assert_eq!(resp.request_digest, req.digest());

        prop_assert_eq!(prober.receive(&resp, resp_time), Ok(()));
        prop_assert!(!prober.in_flight("peer-b"));
        prop_assert_eq!(prober.in_flight_count(), 0);

        let ev = prober.evidence("peer-b", resp_time).expect("fresh evidence");
        prop_assert_eq!(ev.status, LinkStatus::Reachable);
        prop_assert_eq!(ev.observed_at, resp_time);
        prop_assert_eq!(ev.expires_at, resp_time.saturating_add(ttl));
        prop_assert!(ev.is_fresh(resp_time));
        prop_assert_eq!(ev.remaining_ttl(resp_time), ttl);
        prop_assert_eq!(prober.evidence("peer-b", resp_time.saturating_add(ttl)), None);

        let obs = prober.observation(resp_time).expect("observation must exist");
        prop_assert_eq!(obs.observer, "peer-a");
        prop_assert_eq!(obs.scope, scope);
        prop_assert_eq!(obs.expires_at, resp_time.saturating_add(ttl));
        prop_assert_eq!(obs.links.get("peer-b"), Some(&LinkStatus::Reachable));
    }

    #[test]
    fn prop_respond_rejects_wrong_target_bad_signature_and_expired(
        prober_seed in 1u8..=100,
        peer_seed in 101u8..=200,
        nonce in any::<[u8; 32]>(),
        sig_idx in 0usize..64,
        flip_mask in 1u8..=u8::MAX,
        now in 100u64..=10_000,
        timeout in 2u64..=500,
    ) {
        let prober_key = make_key(prober_seed);
        let peer_key = make_key(peer_seed);
        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), peer_key.verifying_key());

        let mut prober = Prober::new(
            "peer-a".to_owned(),
            prober_key.clone(),
            "scope-1".to_owned(),
            ProbeConfig {
                interval: 60,
                jitter: 5,
                timeout,
                ttl: 120,
            },
            peers,
            now,
        )
        .expect("valid prober");

        let req = prober.start("peer-b", nonce, now).expect("start");

        prop_assert_eq!(
            respond(&peer_key, "peer-other", &req, &prober_key.verifying_key(), now),
            Err(RespondError::NotForMe)
        );

        let mut bad_sig_req = req.clone();
        bad_sig_req.signature[sig_idx] ^= flip_mask;
        prop_assert_eq!(
            respond(&peer_key, "peer-b", &bad_sig_req, &prober_key.verifying_key(), now),
            Err(RespondError::BadSignature)
        );

        prop_assert_eq!(
            respond(&peer_key, "peer-b", &req, &prober_key.verifying_key(), req.expires_at),
            Err(RespondError::Expired)
        );
    }

    #[test]
    fn prop_receive_refusals_preserve_in_flight_state(
        prober_seed in 1u8..=100,
        peer_seed in 101u8..=200,
        nonce in any::<[u8; 32]>(),
        sig_idx in 0usize..64,
        flip_mask in 1u8..=u8::MAX,
        now in 100u64..=10_000,
    ) {
        let prober_key = make_key(prober_seed);
        let peer_key = make_key(peer_seed);
        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), peer_key.verifying_key());

        let mut prober = Prober::new(
            "peer-a".to_owned(),
            prober_key.clone(),
            "scope-1".to_owned(),
            ProbeConfig {
                interval: 60,
                jitter: 5,
                timeout: 20,
                ttl: 120,
            },
            peers,
            now,
        )
        .expect("valid prober");

        let req = prober.start("peer-b", nonce, now).expect("start");
        let recv_time = now.saturating_add(5);
        let valid_resp = respond(&peer_key, "peer-b", &req, &prober_key.verifying_key(), recv_time)
            .expect("respond");

        let mut wrong_prober = valid_resp.clone();
        wrong_prober.prober = "peer-z".to_owned();
        prop_assert_eq!(prober.receive(&wrong_prober, recv_time), Err(ProbeError::WrongProber));

        let mut wrong_scope = valid_resp.clone();
        wrong_scope.scope = "scope-other".to_owned();
        prop_assert_eq!(prober.receive(&wrong_scope, recv_time), Err(ProbeError::WrongScope));

        let mut wrong_nonce = valid_resp.clone();
        wrong_nonce.nonce[0] ^= 0xFF;
        prop_assert_eq!(prober.receive(&wrong_nonce, recv_time), Err(ProbeError::WrongNonce));

        let mut wrong_req = valid_resp.clone();
        wrong_req.request_digest[0] ^= 0xFF;
        prop_assert_eq!(prober.receive(&wrong_req, recv_time), Err(ProbeError::WrongRequest));

        let mut future_time = valid_resp.clone();
        future_time.responded_at = recv_time.saturating_add(1);
        prop_assert_eq!(prober.receive(&future_time, recv_time), Err(ProbeError::BadTime));

        prop_assert_eq!(prober.receive(&valid_resp, req.expires_at), Err(ProbeError::Late));

        let mut bad_sig = valid_resp;
        bad_sig.signature[sig_idx] ^= flip_mask;
        prop_assert_eq!(prober.receive(&bad_sig, recv_time), Err(ProbeError::BadSignature));

        // Every refusal leaves the in-flight probe intact and records no evidence.
        prop_assert!(prober.in_flight("peer-b"));
        prop_assert_eq!(prober.fresh_evidence_count(recv_time), 0);
    }

    #[test]
    fn prop_timeout_marks_unreachable_and_disable_enable_rollback(
        prober_seed in 1u8..=100,
        peer_seed in 101u8..=200,
        nonce in any::<[u8; 32]>(),
        now in 100u64..=10_000,
        timeout in 1u64..=200,
        ttl in 1u64..=500,
    ) {
        let prober_key = make_key(prober_seed);
        let peer_key = make_key(peer_seed);
        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), peer_key.verifying_key());

        let mut prober = Prober::new(
            "peer-a".to_owned(),
            prober_key,
            "scope-1".to_owned(),
            ProbeConfig {
                interval: 60,
                jitter: 5,
                timeout,
                ttl,
            },
            peers,
            now,
        )
        .expect("valid prober");

        let req = prober.start("peer-b", nonce, now).expect("start");
        let expired = prober.expire(req.expires_at);
        prop_assert_eq!(expired, vec!["peer-b".to_owned()]);
        prop_assert!(!prober.in_flight("peer-b"));
        let ev = prober.evidence("peer-b", req.expires_at).expect("unreachable evidence");
        prop_assert_eq!(ev.status, LinkStatus::Unreachable);

        prober.disable();
        prop_assert!(!prober.is_enabled());
        prop_assert_eq!(prober.peer_count(), 1);
        prop_assert_eq!(prober.fresh_evidence_count(req.expires_at), 0);
        prop_assert_eq!(prober.start("peer-b", nonce, req.expires_at), Err(ProbeError::Disabled));

        let resume_at = req.expires_at.saturating_add(10);
        prober.enable(resume_at);
        prop_assert!(prober.is_enabled());
        prop_assert_eq!(prober.due(resume_at), vec!["peer-b".to_owned()]);
    }
}

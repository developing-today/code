#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based tests for `id_sync::federation::slices::b24_topology_probe`
//! (Run 75, seed `f15c864a9f6ebde6`).

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b23_routing_state::LinkStatus;
use id_sync::federation::slices::b24_topology_probe::{
    ConfigError, Evidence, ProbeConfig, ProbeError, ProbeRequest, Prober, REQUEST_DOMAIN,
    RESPONSE_DOMAIN, RespondError, respond,
};
use proptest::prelude::*;

fn valid_config() -> impl Strategy<Value = ProbeConfig> {
    (
        0u64..=1_000u64,
        0u64..=1_000u64,
        1u64..=1_000u64,
        1u64..=1_000u64,
    )
        .prop_map(|(interval, jitter, timeout, ttl)| ProbeConfig {
            interval,
            jitter,
            timeout,
            ttl,
        })
}

proptest! {
    #[test]
    fn request_and_response_preimages_are_domain_separated_and_injective(
        prober in "[a-z0-9-]{1,12}",
        target in "[a-z0-9-]{1,12}",
        scope in "[a-z0-9/]{1,16}",
        nonce in any::<[u8; 32]>(),
        sent_at in any::<u64>(),
        expires_at in any::<u64>(),
        sig in any::<[u8; 32]>(),
    ) {
        let mut signature = [0u8; 64];
        signature[..32].copy_from_slice(&sig);
        let req = ProbeRequest {
            prober,
            target,
            scope,
            nonce,
            sent_at,
            expires_at,
            signature,
        };
        let pre = req.preimage();
        prop_assert!(pre.starts_with(REQUEST_DOMAIN));
        let d1 = req.digest();
        prop_assert_eq!(d1, req.digest());

        let mut flipped_nonce = req.clone();
        flipped_nonce.nonce[0] ^= 1;
        prop_assert_ne!(req.preimage(), flipped_nonce.preimage());
        prop_assert_ne!(d1, flipped_nonce.digest());

        let mut flipped_sig = req.clone();
        flipped_sig.signature[63] ^= 1;
        prop_assert_eq!(req.preimage(), flipped_sig.preimage());
        prop_assert_ne!(d1, flipped_sig.digest());
    }

    #[test]
    fn prober_new_rejects_self_probe_and_zero_durations(
        seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        interval in 0u64..500u64,
        jitter in 0u64..500u64,
        now in 0u64..10_000u64,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let peer_key = SigningKey::from_bytes(&peer_seed);

        let mut self_peers = BTreeMap::new();
        self_peers.insert("node-a".to_owned(), peer_key.verifying_key());
        let ok_cfg = ProbeConfig {
            interval,
            jitter,
            timeout: 10,
            ttl: 20,
        };
        prop_assert_eq!(
            Prober::new("node-a".to_owned(), key.clone(), "s".to_owned(), ok_cfg, self_peers, now).unwrap_err(),
            ConfigError::SelfProbe
        );

        let mut peers = BTreeMap::new();
        peers.insert("node-b".to_owned(), peer_key.verifying_key());
        let zero_timeout = ProbeConfig { interval, jitter, timeout: 0, ttl: 20 };
        prop_assert_eq!(
            Prober::new("node-a".to_owned(), key.clone(), "s".to_owned(), zero_timeout, peers.clone(), now).unwrap_err(),
            ConfigError::ZeroDuration
        );
        let zero_ttl = ProbeConfig { interval, jitter, timeout: 10, ttl: 0 };
        prop_assert_eq!(
            Prober::new("node-a".to_owned(), key, "s".to_owned(), zero_ttl, peers, now).unwrap_err(),
            ConfigError::ZeroDuration
        );
    }

    #[test]
    fn probe_round_trip_and_refusal_paths_preserve_state(
        prober_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        wrong_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        cfg in valid_config(),
        t0 in 0u64..100_000u64,
        resp_offset_frac in 0u64..1_000u64,
    ) {
        let prober_key = SigningKey::from_bytes(&prober_seed);
        let peer_key = SigningKey::from_bytes(&peer_seed);
        let wrong_key = SigningKey::from_bytes(&wrong_seed);

        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), peer_key.verifying_key());

        let mut prober = Prober::new(
            "peer-a".to_owned(),
            prober_key.clone(),
            "world/main".to_owned(),
            cfg,
            peers,
            t0,
        )
        .unwrap();

        prop_assert_eq!(prober.peer_count(), 1);
        prop_assert_eq!(prober.due(t0), vec!["peer-b".to_owned()]);
        prop_assert_eq!(prober.start("unknown", nonce, t0), Err(ProbeError::UnknownPeer));

        let req = prober.start("peer-b", nonce, t0).unwrap();
        prop_assert!(prober.in_flight("peer-b"));
        prop_assert_eq!(prober.in_flight_count(), 1);
        prop_assert_eq!(prober.start("peer-b", nonce, t0), Err(ProbeError::InFlight));

        // Responder error paths.
        prop_assert_eq!(
            respond(&peer_key, "other-peer", &req, &prober_key.verifying_key(), t0),
            Err(RespondError::NotForMe)
        );
        prop_assert_eq!(
            respond(&peer_key, "peer-b", &req, &prober_key.verifying_key(), req.expires_at),
            Err(RespondError::Expired)
        );
        if wrong_key.verifying_key() != prober_key.verifying_key() {
            prop_assert_eq!(
                respond(&peer_key, "peer-b", &req, &wrong_key.verifying_key(), t0),
                Err(RespondError::BadSignature)
            );
        }

        // Valid response at t_resp in [t0, req.expires_at).
        let span = req.expires_at.saturating_sub(t0);
        let offset = if span > 0 { resp_offset_frac % span } else { 0 };
        let t_resp = t0.saturating_add(offset);
        let resp = respond(&peer_key, "peer-b", &req, &prober_key.verifying_key(), t_resp).unwrap();
        prop_assert!(resp.preimage().starts_with(RESPONSE_DOMAIN));

        // Refusals leave in-flight probe untouched.
        let mut wrong_prober = resp.clone();
        wrong_prober.prober = "someone-else".to_owned();
        prop_assert_eq!(prober.receive(&wrong_prober, t_resp), Err(ProbeError::WrongProber));

        let mut wrong_scope = resp.clone();
        wrong_scope.scope = "other/scope".to_owned();
        prop_assert_eq!(prober.receive(&wrong_scope, t_resp), Err(ProbeError::WrongScope));

        let mut wrong_nonce = resp.clone();
        wrong_nonce.nonce[0] ^= 1;
        prop_assert_eq!(prober.receive(&wrong_nonce, t_resp), Err(ProbeError::WrongNonce));

        let mut wrong_req = resp.clone();
        wrong_req.request_digest[0] ^= 1;
        prop_assert_eq!(prober.receive(&wrong_req, t_resp), Err(ProbeError::WrongRequest));

        prop_assert_eq!(prober.receive(&resp, req.expires_at), Err(ProbeError::Late));

        let mut bad_sig = resp.clone();
        bad_sig.signature[0] ^= 1;
        prop_assert_eq!(prober.receive(&bad_sig, t_resp), Err(ProbeError::BadSignature));
        prop_assert!(prober.in_flight("peer-b"));

        // Valid receive clears in_flight and records Reachable evidence.
        prop_assert!(prober.receive(&resp, t_resp).is_ok());
        prop_assert!(!prober.in_flight("peer-b"));
        prop_assert_eq!(prober.receive(&resp, t_resp), Err(ProbeError::Unsolicited));

        let ev = prober.evidence("peer-b", t_resp).unwrap();
        prop_assert_eq!(ev.status, LinkStatus::Reachable);
        prop_assert_eq!(ev.observed_at, t_resp);
        prop_assert_eq!(ev.expires_at, t_resp.saturating_add(cfg.ttl));
        prop_assert!(ev.is_fresh(t_resp));
        prop_assert_eq!(ev.remaining_ttl(t_resp), cfg.ttl);
        prop_assert!(!ev.is_fresh(ev.expires_at));
        prop_assert_eq!(ev.remaining_ttl(ev.expires_at), 0);

        let obs = prober.observation(t_resp).unwrap();
        prop_assert_eq!(obs.observer, "peer-a");
        prop_assert_eq!(obs.scope, "world/main");
        prop_assert_eq!(obs.expires_at, ev.expires_at);
        prop_assert_eq!(obs.links.get("peer-b"), Some(&LinkStatus::Reachable));
        prop_assert!(prober.observation(ev.expires_at).is_none());
    }

    #[test]
    fn expire_marks_unreachable_and_disable_enable_resets_state(
        prober_seed in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        seed_c in any::<[u8; 32]>(),
        nonce_b in any::<[u8; 32]>(),
        nonce_c in any::<[u8; 32]>(),
        cfg in valid_config(),
        t0 in 0u64..100_000u64,
    ) {
        let prober_key = SigningKey::from_bytes(&prober_seed);
        let key_b = SigningKey::from_bytes(&seed_b);
        let key_c = SigningKey::from_bytes(&seed_c);

        let mut peers = BTreeMap::new();
        peers.insert("peer-c".to_owned(), key_c.verifying_key());
        peers.insert("peer-b".to_owned(), key_b.verifying_key());

        let mut prober = Prober::new(
            "peer-a".to_owned(),
            prober_key,
            "scope".to_owned(),
            cfg,
            peers,
            t0,
        )
        .unwrap();

        let req_b = prober.start("peer-b", nonce_b, t0).unwrap();
        let _req_c = prober.start("peer-c", nonce_c, t0).unwrap();
        prop_assert_eq!(prober.in_flight_count(), 2);

        let expired = prober.expire(req_b.expires_at);
        prop_assert_eq!(expired, vec!["peer-b".to_owned(), "peer-c".to_owned()]);
        prop_assert_eq!(prober.in_flight_count(), 0);
        prop_assert_eq!(prober.fresh_evidence_count(req_b.expires_at), 2);
        prop_assert_eq!(
            prober.evidence("peer-b", req_b.expires_at).unwrap().status,
            LinkStatus::Unreachable
        );

        // Rollback via disable clears in-flight & evidence, preserves peers.
        prober.disable();
        prop_assert!(!prober.is_enabled());
        prop_assert_eq!(prober.peer_count(), 2);
        prop_assert_eq!(prober.fresh_evidence_count(req_b.expires_at), 0);
        prop_assert!(prober.due(req_b.expires_at).is_empty());
        prop_assert_eq!(prober.start("peer-b", nonce_b, req_b.expires_at), Err(ProbeError::Disabled));

        // Re-enable makes all peers due at t_resume.
        let t_resume = req_b.expires_at.saturating_add(5);
        prober.enable(t_resume);
        prop_assert!(prober.is_enabled());
        prop_assert_eq!(prober.due(t_resume), vec!["peer-b".to_owned(), "peer-c".to_owned()]);
    }

    #[test]
    fn evidence_remaining_ttl_saturates_without_underflow(
        observed_at in any::<u64>(),
        expires_at in any::<u64>(),
        now in any::<u64>(),
    ) {
        let ev = Evidence {
            status: LinkStatus::Reachable,
            observed_at,
            expires_at,
        };
        prop_assert_eq!(ev.is_fresh(now), now < expires_at);
        prop_assert_eq!(ev.remaining_ttl(now), expires_at.saturating_sub(now));
    }
}

#[test]
fn error_labels_are_non_empty_snake_case() {
    for s in [
        ConfigError::SelfProbe.as_str(),
        ConfigError::ZeroDuration.as_str(),
        RespondError::NotForMe.as_str(),
        RespondError::BadSignature.as_str(),
        RespondError::Expired.as_str(),
        ProbeError::Disabled.as_str(),
        ProbeError::UnknownPeer.as_str(),
        ProbeError::InFlight.as_str(),
        ProbeError::Unsolicited.as_str(),
        ProbeError::WrongProber.as_str(),
        ProbeError::WrongScope.as_str(),
        ProbeError::WrongNonce.as_str(),
        ProbeError::WrongRequest.as_str(),
        ProbeError::BadTime.as_str(),
        ProbeError::Late.as_str(),
        ProbeError::BadSignature.as_str(),
    ] {
        assert!(!s.is_empty());
        assert!(s.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'));
    }
}

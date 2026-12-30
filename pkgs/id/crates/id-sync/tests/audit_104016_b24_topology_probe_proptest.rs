#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit suite for `id_sync::federation::slices::b24_topology_probe`.
//!
//! Covers request/response preimage domain separation and bit-flip sensitivity,
//! `Prober::new` config validation, full `start -> respond -> receive` lifecycle,
//! refusal non-mutation invariants, timeout expiration, `disable`/`enable` rollback,
//! and saturating `u64::MAX` boundary behavior.

use std::collections::BTreeMap;

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b23_routing_state::LinkStatus;
use id_sync::federation::slices::b24_topology_probe::{
    ConfigError, Evidence, ProbeConfig, ProbeError, ProbeRequest, ProbeResponse, Prober,
    REQUEST_DOMAIN, RESPONSE_DOMAIN, RespondError, respond,
};
use proptest::prelude::*;

fn key_from_seed(seed: [u8; 32]) -> SigningKey {
    SigningKey::from_bytes(&seed)
}

fn arb_peer_id() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,16}"
}

fn arb_scope() -> impl Strategy<Value = String> {
    "[a-z0-9:/_-]{1,20}"
}

fn arb_valid_config() -> impl Strategy<Value = ProbeConfig> {
    (
        0u64..10_000,
        0u64..10_000,
        1u64..10_000,
        1u64..100_000,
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
    fn request_and_response_preimages_are_domain_separated_and_sensitive(
        prober in arb_peer_id(),
        target in arb_peer_id(),
        scope in arb_scope(),
        nonce in any::<[u8; 32]>(),
        sent_at in any::<u64>(),
        expires_at in any::<u64>(),
        responded_at in any::<u64>(),
        sig_byte in any::<u8>(),
        flip_idx in 0usize..32,
    ) {
        let req = ProbeRequest {
            prober: prober.clone(),
            target: target.clone(),
            scope: scope.clone(),
            nonce,
            sent_at,
            expires_at,
            signature: [sig_byte; 64],
        };
        let pre = req.preimage();
        prop_assert!(pre.starts_with(REQUEST_DOMAIN));
        prop_assert_eq!(pre, req.preimage());

        let mut flipped_nonce = nonce;
        flipped_nonce[flip_idx] ^= 0x01;
        let req_flipped = ProbeRequest {
            nonce: flipped_nonce,
            ..req.clone()
        };
        prop_assert_ne!(req.preimage(), req_flipped.preimage());
        prop_assert_ne!(req.digest(), req_flipped.digest());

        let mut req_sig_flipped = req.clone();
        req_sig_flipped.signature[0] ^= 0x80;
        prop_assert_eq!(req.preimage(), req_sig_flipped.preimage());
        prop_assert_ne!(req.digest(), req_sig_flipped.digest());

        let resp = ProbeResponse {
            responder: target,
            prober,
            scope,
            nonce,
            request_digest: req.digest(),
            responded_at,
            signature: [sig_byte; 64],
        };
        let resp_pre = resp.preimage();
        prop_assert!(resp_pre.starts_with(RESPONSE_DOMAIN));
        prop_assert_ne!(&resp_pre, &pre);
    }

    #[test]
    fn prober_config_rejects_self_probe_and_zero_durations(
        me in arb_peer_id(),
        scope in arb_scope(),
        seed in any::<[u8; 32]>(),
        interval in any::<u64>(),
        jitter in any::<u64>(),
        timeout in 1u64..10_000,
        ttl in 1u64..10_000,
        now in any::<u64>(),
    ) {
        let key = key_from_seed(seed);
        let mut self_peers = BTreeMap::new();
        self_peers.insert(me.clone(), key.verifying_key());

        let valid_cfg = ProbeConfig {
            interval,
            jitter,
            timeout,
            ttl,
        };
        prop_assert_eq!(
            Prober::new(me.clone(), key.clone(), scope.clone(), valid_cfg, self_peers, now)
                .unwrap_err(),
            ConfigError::SelfProbe
        );

        let zero_timeout = ProbeConfig {
            timeout: 0,
            ..valid_cfg
        };
        prop_assert_eq!(
            Prober::new(me.clone(), key.clone(), scope.clone(), zero_timeout, BTreeMap::new(), now)
                .unwrap_err(),
            ConfigError::ZeroDuration
        );

        let zero_ttl = ProbeConfig {
            ttl: 0,
            ..valid_cfg
        };
        prop_assert_eq!(
            Prober::new(me, key, scope, zero_ttl, BTreeMap::new(), now).unwrap_err(),
            ConfigError::ZeroDuration
        );
    }

    #[test]
    fn full_probe_lifecycle_and_observation_invariants(
        prober_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        scope in arb_scope(),
        cfg in arb_valid_config(),
        nonce in any::<[u8; 32]>(),
        t0 in 0u64..1_000_000_000,
        resp_offset_frac in 0u64..100,
        recv_extra_frac in 0u64..100,
    ) {
        let prober_key = key_from_seed(prober_seed);
        let peer_key = key_from_seed(peer_seed);
        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), peer_key.verifying_key());

        let mut prober = Prober::new(
            "peer-a".to_owned(),
            prober_key.clone(),
            scope.clone(),
            cfg,
            peers,
            t0,
        )
        .unwrap();

        prop_assert_eq!(prober.due(t0), vec!["peer-b".to_owned()]);
        let req = prober.start("peer-b", nonce, t0).unwrap();
        prop_assert!(prober.in_flight("peer-b"));
        prop_assert_eq!(prober.in_flight_count(), 1);
        prop_assert!(prober.due(t0).is_empty());
        prop_assert_eq!(prober.start("peer-b", nonce, t0).unwrap_err(), ProbeError::InFlight);

        // Pick responder and receiver timestamps strictly inside [t0, t0 + timeout).
        let max_offset = cfg.timeout - 1;
        let resp_at = t0 + (resp_offset_frac % (max_offset + 1));
        let rem = (t0 + max_offset) - resp_at;
        let recv_at = resp_at + (recv_extra_frac % (rem + 1));

        let resp = respond(
            &peer_key,
            "peer-b",
            &req,
            &prober_key.verifying_key(),
            resp_at,
        )
        .unwrap();
        prop_assert_eq!(prober.receive(&resp, recv_at), Ok(()));
        prop_assert!(!prober.in_flight("peer-b"));
        prop_assert_eq!(prober.in_flight_count(), 0);
        prop_assert_eq!(prober.fresh_evidence_count(recv_at), 1);

        let ev = prober.evidence("peer-b", recv_at).unwrap();
        prop_assert_eq!(ev.status, LinkStatus::Reachable);
        prop_assert_eq!(ev.observed_at, recv_at);
        prop_assert_eq!(ev.expires_at, recv_at.saturating_add(cfg.ttl));
        prop_assert!(ev.is_fresh(recv_at));
        prop_assert_eq!(ev.remaining_ttl(recv_at), cfg.ttl);
        prop_assert!(!ev.is_fresh(ev.expires_at));
        prop_assert_eq!(ev.remaining_ttl(ev.expires_at), 0);

        let obs = prober.observation(recv_at).unwrap();
        prop_assert_eq!(obs.observer, "peer-a");
        prop_assert_eq!(obs.scope, scope);
        prop_assert_eq!(obs.observed_at, recv_at);
        prop_assert_eq!(obs.expires_at, ev.expires_at);
        prop_assert_eq!(obs.links.get("peer-b"), Some(&LinkStatus::Reachable));

        // After TTL expiry, evidence and observation disappear.
        prop_assert!(prober.evidence("peer-b", ev.expires_at).is_none());
        prop_assert!(prober.observation(ev.expires_at).is_none());
    }

    #[test]
    fn respond_and_receive_refusals_do_not_mutate_in_flight_state(
        prober_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        t0 in 10u64..1_000_000,
    ) {
        prop_assume!(peer_seed != other_seed);
        let prober_key = key_from_seed(prober_seed);
        let peer_key = key_from_seed(peer_seed);
        let other_key = key_from_seed(other_seed);

        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), peer_key.verifying_key());
        let cfg = ProbeConfig {
            interval: 60,
            jitter: 10,
            timeout: 20,
            ttl: 120,
        };
        let mut prober = Prober::new(
            "peer-a".to_owned(),
            prober_key.clone(),
            "scope-x".to_owned(),
            cfg,
            peers,
            t0,
        )
        .unwrap();

        prop_assert_eq!(
            prober.start("unknown", nonce, t0).unwrap_err(),
            ProbeError::UnknownPeer
        );

        let req = prober.start("peer-b", nonce, t0).unwrap();

        // Responder refusals.
        prop_assert_eq!(
            respond(&peer_key, "wrong-peer", &req, &prober_key.verifying_key(), t0).unwrap_err(),
            RespondError::NotForMe
        );
        prop_assert_eq!(
            respond(&peer_key, "peer-b", &req, &other_key.verifying_key(), t0).unwrap_err(),
            RespondError::BadSignature
        );
        prop_assert_eq!(
            respond(&peer_key, "peer-b", &req, &prober_key.verifying_key(), req.expires_at)
                .unwrap_err(),
            RespondError::Expired
        );

        // Valid response, then mutate individual fields and re-sign with peer_key.
        let valid_resp = respond(&peer_key, "peer-b", &req, &prober_key.verifying_key(), t0 + 1)
            .unwrap();

        let mut wrong_prober = valid_resp.clone();
        wrong_prober.prober = "peer-z".to_owned();
        wrong_prober.signature = peer_key.sign(&wrong_prober.preimage()).to_bytes();
        prop_assert_eq!(prober.receive(&wrong_prober, t0 + 2), Err(ProbeError::WrongProber));

        let mut wrong_scope = valid_resp.clone();
        wrong_scope.scope = "scope-y".to_owned();
        wrong_scope.signature = peer_key.sign(&wrong_scope.preimage()).to_bytes();
        prop_assert_eq!(prober.receive(&wrong_scope, t0 + 2), Err(ProbeError::WrongScope));

        let mut wrong_nonce = valid_resp.clone();
        wrong_nonce.nonce[0] ^= 0xff;
        wrong_nonce.signature = peer_key.sign(&wrong_nonce.preimage()).to_bytes();
        prop_assert_eq!(prober.receive(&wrong_nonce, t0 + 2), Err(ProbeError::WrongNonce));

        let mut wrong_req = valid_resp.clone();
        wrong_req.request_digest[0] ^= 0xff;
        wrong_req.signature = peer_key.sign(&wrong_req.preimage()).to_bytes();
        prop_assert_eq!(prober.receive(&wrong_req, t0 + 2), Err(ProbeError::WrongRequest));

        // BadTime: responded_at > now
        prop_assert_eq!(prober.receive(&valid_resp, t0), Err(ProbeError::BadTime));
        // Late: now >= expires_at
        prop_assert_eq!(prober.receive(&valid_resp, req.expires_at), Err(ProbeError::Late));
        // BadSignature: signed by wrong key
        let mut bad_sig = valid_resp.clone();
        bad_sig.signature = other_key.sign(&bad_sig.preimage()).to_bytes();
        prop_assert_eq!(prober.receive(&bad_sig, t0 + 2), Err(ProbeError::BadSignature));

        // In-flight probe must still be untouched and no evidence recorded.
        prop_assert!(prober.in_flight("peer-b"));
        prop_assert_eq!(prober.fresh_evidence_count(t0 + 2), 0);

        // Unsolicited response for a non-in-flight peer.
        let mut unsolicited = valid_resp;
        unsolicited.responder = "peer-c".to_owned();
        prop_assert_eq!(prober.receive(&unsolicited, t0 + 2), Err(ProbeError::Unsolicited));
    }

    #[test]
    fn expire_and_disable_enable_rollback_behave_deterministically(
        prober_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        t0 in 0u64..1_000_000,
        timeout in 1u64..500,
        ttl in 1u64..5_000,
    ) {
        let prober_key = key_from_seed(prober_seed);
        let peer_key = key_from_seed(peer_seed);
        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), peer_key.verifying_key());

        let cfg = ProbeConfig {
            interval: 100,
            jitter: u64::MAX,
            timeout,
            ttl,
        };
        let mut prober = Prober::new(
            "peer-a".to_owned(),
            prober_key,
            "scope-1".to_owned(),
            cfg,
            peers,
            t0,
        )
        .unwrap();

        // Jitter = u64::MAX must never panic or divide by zero.
        let req = prober.start("peer-b", nonce, t0).unwrap();
        prop_assert!(prober.expire(req.expires_at - 1).is_empty());
        let expired = prober.expire(req.expires_at);
        prop_assert_eq!(expired, vec!["peer-b".to_owned()]);
        prop_assert!(!prober.in_flight("peer-b"));

        let ev = prober.evidence("peer-b", req.expires_at).unwrap();
        prop_assert_eq!(ev, Evidence {
            status: LinkStatus::Unreachable,
            observed_at: req.expires_at,
            expires_at: req.expires_at.saturating_add(ttl),
        });

        // Disable clears in-flight and evidence but retains peers.
        prober.disable();
        prop_assert!(!prober.is_enabled());
        prop_assert_eq!(prober.peer_count(), 1);
        prop_assert!(prober.due(t0 + 10_000).is_empty());
        prop_assert_eq!(prober.start("peer-b", nonce, t0 + 10_000).unwrap_err(), ProbeError::Disabled);
        prop_assert_eq!(prober.fresh_evidence_count(req.expires_at), 0);

        // Enable makes all configured peers due at the new timestamp.
        let resume_at = req.expires_at.saturating_add(10);
        prober.enable(resume_at);
        prop_assert!(prober.is_enabled());
        prop_assert_eq!(prober.due(resume_at), vec!["peer-b".to_owned()]);
    }
}

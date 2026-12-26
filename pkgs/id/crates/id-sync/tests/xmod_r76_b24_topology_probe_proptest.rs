#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `id_sync::federation::slices::b24_topology_probe` (Run 76 audit, Refs #4406).

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b23_routing_state::LinkStatus;
use id_sync::federation::slices::b24_topology_probe::{
    ConfigError, Nonce, ProbeConfig, ProbeError, Prober, REQUEST_DOMAIN, RESPONSE_DOMAIN,
    RespondError, respond,
};
use proptest::prelude::*;

fn probe_config_strategy() -> impl Strategy<Value = ProbeConfig> {
    (1u64..1_000, 0u64..200, 1u64..100, 1u64..500).prop_map(|(interval, jitter, timeout, ttl)| {
        ProbeConfig {
            interval,
            jitter,
            timeout,
            ttl,
        }
    })
}

proptest! {
    #[test]
    fn prober_new_rejects_self_probe_and_zero_durations(
        key_seed in any::<[u8; 32]>(),
        interval in 0u64..500,
        jitter in 0u64..200,
        timeout in 0u64..100,
        ttl in 0u64..100,
        now in 0u64..10_000,
    ) {
        let key = SigningKey::from_bytes(&key_seed);

        let mut self_peers = BTreeMap::new();
        self_peers.insert("node-a".to_owned(), key.verifying_key());
        let valid_cfg = ProbeConfig {
            interval: 10,
            jitter: 5,
            timeout: 5,
            ttl: 20,
        };
        prop_assert_eq!(
            Prober::new("node-a".to_owned(), key.clone(), "s".to_owned(), valid_cfg, self_peers, now)
                .unwrap_err(),
            ConfigError::SelfProbe
        );

        let cfg = ProbeConfig {
            interval,
            jitter,
            timeout,
            ttl,
        };
        let res = Prober::new("node-a".to_owned(), key, "s".to_owned(), cfg, BTreeMap::new(), now);
        if timeout == 0 || ttl == 0 {
            prop_assert_eq!(res.unwrap_err(), ConfigError::ZeroDuration);
        } else {
            prop_assert!(res.is_ok());
        }
    }

    #[test]
    fn nonce_bound_probe_round_trip_updates_evidence_and_observation(
        prober_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<Nonce>(),
        config in probe_config_strategy(),
        scope in "[a-z0-9/._-]{1,16}",
        t0 in 0u64..1_000_000,
        rtt_frac in 0u64..100,
    ) {
        prop_assume!(prober_seed != peer_seed);
        let prober_key = SigningKey::from_bytes(&prober_seed);
        let peer_key = SigningKey::from_bytes(&peer_seed);

        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), peer_key.verifying_key());

        let mut prober = Prober::new(
            "peer-a".to_owned(),
            prober_key.clone(),
            scope.clone(),
            config,
            peers,
            t0,
        )
        .unwrap();

        prop_assert_eq!(prober.due(t0), vec!["peer-b".to_owned()]);
        prop_assert_eq!(prober.observation(t0), None);
        prop_assert_eq!(prober.start("unknown", nonce, t0), Err(ProbeError::UnknownPeer));

        let req = prober.start("peer-b", nonce, t0).unwrap();
        prop_assert!(req.preimage().starts_with(REQUEST_DOMAIN));
        prop_assert_eq!(req.expires_at, t0.saturating_add(config.timeout));
        prop_assert!(prober.in_flight("peer-b"));
        prop_assert_eq!(prober.start("peer-b", nonce, t0), Err(ProbeError::InFlight));
        prop_assert!(prober.due(t0).is_empty());

        // Compute responder and receive timestamps strictly inside [t0, t0 + timeout).
        let resp_offset = rtt_frac % config.timeout;
        let t_resp = t0 + resp_offset;
        let t_recv = t_resp;

        let resp = respond(&peer_key, "peer-b", &req, &prober_key.verifying_key(), t_resp).unwrap();
        prop_assert!(resp.preimage().starts_with(RESPONSE_DOMAIN));
        prop_assert_eq!(resp.nonce, nonce);
        prop_assert_eq!(resp.request_digest, req.digest());

        prop_assert_eq!(prober.receive(&resp, t_recv), Ok(()));
        prop_assert!(!prober.in_flight("peer-b"));
        prop_assert_eq!(prober.in_flight_count(), 0);

        let ev = prober.evidence("peer-b", t_recv).unwrap();
        prop_assert_eq!(ev.status, LinkStatus::Reachable);
        prop_assert_eq!(ev.observed_at, t_recv);
        prop_assert_eq!(ev.expires_at, t_recv.saturating_add(config.ttl));
        prop_assert!(ev.is_fresh(t_recv));
        prop_assert_eq!(ev.remaining_ttl(t_recv), config.ttl);

        let obs = prober.observation(t_recv).unwrap();
        prop_assert_eq!(obs.observer, "peer-a");
        prop_assert_eq!(obs.scope, scope);
        prop_assert_eq!(obs.expires_at, ev.expires_at);
        prop_assert_eq!(obs.links.get("peer-b"), Some(&LinkStatus::Reachable));

        // Evidence expires at >= expires_at.
        prop_assert_eq!(prober.evidence("peer-b", ev.expires_at), None);
        prop_assert_eq!(prober.observation(ev.expires_at), None);
        prop_assert_eq!(prober.fresh_evidence_count(ev.expires_at), 0);
    }

    #[test]
    fn respond_and_receive_refuse_forgeries_mismatches_and_late_answers_without_mutation(
        prober_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        rogue_seed in any::<[u8; 32]>(),
        nonce in any::<Nonce>(),
        config in probe_config_strategy(),
        t0 in 10u64..100_000,
        flip_idx in 0usize..64,
    ) {
        prop_assume!(prober_seed != peer_seed && peer_seed != rogue_seed && prober_seed != rogue_seed);
        let prober_key = SigningKey::from_bytes(&prober_seed);
        let peer_key = SigningKey::from_bytes(&peer_seed);
        let rogue_key = SigningKey::from_bytes(&rogue_seed);

        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), peer_key.verifying_key());
        let mut prober = Prober::new(
            "peer-a".to_owned(),
            prober_key.clone(),
            "scope-a".to_owned(),
            config,
            peers,
            t0,
        )
        .unwrap();

        let req = prober.start("peer-b", nonce, t0).unwrap();

        // Responder refusals: NotForMe, BadSignature, Expired.
        prop_assert_eq!(
            respond(&peer_key, "peer-c", &req, &prober_key.verifying_key(), t0),
            Err(RespondError::NotForMe)
        );
        prop_assert_eq!(
            respond(&peer_key, "peer-b", &req, &rogue_key.verifying_key(), t0),
            Err(RespondError::BadSignature)
        );
        prop_assert_eq!(
            respond(&peer_key, "peer-b", &req, &prober_key.verifying_key(), req.expires_at),
            Err(RespondError::Expired)
        );

        let valid_resp = respond(&peer_key, "peer-b", &req, &prober_key.verifying_key(), t0).unwrap();

        // Wrong prober
        let mut wrong_prober = valid_resp.clone();
        wrong_prober.prober = "peer-z".to_owned();
        prop_assert_eq!(prober.receive(&wrong_prober, t0), Err(ProbeError::WrongProber));

        // Wrong scope
        let mut wrong_scope = valid_resp.clone();
        wrong_scope.scope = "scope-other".to_owned();
        prop_assert_eq!(prober.receive(&wrong_scope, t0), Err(ProbeError::WrongScope));

        // Wrong nonce
        let mut wrong_nonce = valid_resp.clone();
        wrong_nonce.nonce[0] ^= 0xFF;
        prop_assert_eq!(prober.receive(&wrong_nonce, t0), Err(ProbeError::WrongNonce));

        // Wrong request digest
        let mut wrong_req = valid_resp.clone();
        wrong_req.request_digest[0] ^= 0xFF;
        prop_assert_eq!(prober.receive(&wrong_req, t0), Err(ProbeError::WrongRequest));

        // Late response (now >= request.expires_at)
        prop_assert_eq!(prober.receive(&valid_resp, req.expires_at), Err(ProbeError::Late));

        // BadTime (responded_at < sent_at or > now)
        let mut early_resp = valid_resp.clone();
        early_resp.responded_at = t0 - 1;
        prop_assert_eq!(prober.receive(&early_resp, t0), Err(ProbeError::BadTime));

        // BadSignature (bit flip or signed by rogue key)
        let mut bad_sig = valid_resp.clone();
        bad_sig.signature[flip_idx] ^= 0x01;
        prop_assert_eq!(prober.receive(&bad_sig, t0), Err(ProbeError::BadSignature));

        let rogue_resp = respond(&rogue_key, "peer-b", &req, &prober_key.verifying_key(), t0).unwrap();
        prop_assert_eq!(prober.receive(&rogue_resp, t0), Err(ProbeError::BadSignature));

        // None of the refusals mutated in-flight or evidence state.
        prop_assert!(prober.in_flight("peer-b"));
        prop_assert_eq!(prober.evidence("peer-b", t0), None);

        // Expiring after timeout marks peer unreachable; disable clears all state.
        let expired = prober.expire(req.expires_at);
        prop_assert_eq!(expired, vec!["peer-b".to_owned()]);
        prop_assert!(!prober.in_flight("peer-b"));
        let ev = prober.evidence("peer-b", req.expires_at).unwrap();
        prop_assert_eq!(ev.status, LinkStatus::Unreachable);

        prober.disable();
        prop_assert!(!prober.is_enabled());
        prop_assert_eq!(prober.peer_count(), 1);
        prop_assert_eq!(prober.start("peer-b", nonce, req.expires_at), Err(ProbeError::Disabled));
        prop_assert!(prober.due(req.expires_at).is_empty());
        prop_assert_eq!(prober.evidence("peer-b", req.expires_at), None);

        prober.enable(req.expires_at + 10);
        prop_assert!(prober.is_enabled());
        prop_assert_eq!(prober.due(req.expires_at + 10), vec!["peer-b".to_owned()]);
    }
}

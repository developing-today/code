//! Property-based tests for `id_sync::federation::slices::b24_topology_probe` (Refs #10265).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b23_routing_state::LinkStatus;
use id_sync::federation::slices::b24_topology_probe::{
    ConfigError, Evidence, ProbeConfig, ProbeError, Prober, RespondError, respond,
};
use proptest::prelude::*;

fn make_single_peer_prober(
    prober_seed: [u8; 32],
    peer_seed: [u8; 32],
    config: ProbeConfig,
    now: u64,
) -> (SigningKey, SigningKey, Prober) {
    let prober_key = SigningKey::from_bytes(&prober_seed);
    let peer_key = SigningKey::from_bytes(&peer_seed);
    let mut peers = BTreeMap::new();
    peers.insert("peer-b".to_owned(), peer_key.verifying_key());
    let prober = Prober::new(
        "peer-a".to_owned(),
        prober_key.clone(),
        "scope-alpha".to_owned(),
        config,
        peers,
        now,
    )
    .unwrap();
    (prober_key, peer_key, prober)
}

proptest! {
    #[test]
    fn config_rejects_self_probe_and_zero_durations(
        prober_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        me in "[a-z]{3,10}",
        interval in 0u64..=5,
        timeout in 0u64..=5,
        ttl in 0u64..=5,
        jitter in 0u64..=5,
        now in 0u64..=10_000,
    ) {
        let prober_key = SigningKey::from_bytes(&prober_seed);
        let peer_key = SigningKey::from_bytes(&peer_seed);

        let mut self_peers = BTreeMap::new();
        self_peers.insert(me.clone(), peer_key.verifying_key());
        let valid_cfg = ProbeConfig {
            interval: 10,
            jitter,
            timeout: 5,
            ttl: 20,
        };
        let self_res = Prober::new(
            me.clone(),
            prober_key.clone(),
            "scope".to_owned(),
            valid_cfg,
            self_peers,
            now,
        );
        prop_assert_eq!(self_res.unwrap_err(), ConfigError::SelfProbe);

        if interval == 0 || timeout == 0 || ttl == 0 {
            let mut other_peers = BTreeMap::new();
            other_peers.insert(format!("{me}-other"), peer_key.verifying_key());
            let zero_cfg = ProbeConfig {
                interval,
                jitter,
                timeout,
                ttl,
            };
            let zero_res = Prober::new(
                me,
                prober_key,
                "scope".to_owned(),
                zero_cfg,
                other_peers,
                now,
            );
            prop_assert_eq!(zero_res.unwrap_err(), ConfigError::ZeroDuration);
        }
    }

    #[test]
    fn evidence_freshness_and_remaining_ttl_invariants(
        observed_at in 0u64..=1_000_000,
        ttl in 1u64..=50_000,
        delta in 0u64..=100_000,
    ) {
        let expires_at = observed_at.saturating_add(ttl);
        let ev = Evidence {
            status: LinkStatus::Reachable,
            observed_at,
            expires_at,
        };
        let now = observed_at.saturating_add(delta);
        prop_assert_eq!(ev.is_fresh(now), now < expires_at);
        prop_assert_eq!(ev.remaining_ttl(now), expires_at.saturating_sub(now));
    }

    #[test]
    fn valid_probe_roundtrip_records_reachable_evidence_and_observation(
        prober_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        base_now in 0u64..=1_000_000,
        interval in 1u64..=1_000,
        jitter in 0u64..=500,
        timeout in 2u64..=1_000,
        ttl in 1u64..=10_000,
        resp_frac in 0u64..=100,
        recv_frac in 0u64..=100,
    ) {
        let config = ProbeConfig {
            interval,
            jitter,
            timeout,
            ttl,
        };
        let (prober_key, peer_key, mut prober) =
            make_single_peer_prober(prober_seed, peer_seed, config, base_now);

        prop_assert_eq!(prober.due(base_now), vec!["peer-b".to_owned()]);
        let req = prober.start("peer-b", nonce, base_now).unwrap();
        prop_assert!(prober.in_flight("peer-b"));
        prop_assert_eq!(prober.in_flight_count(), 1);
        prop_assert_eq!(
            prober.start("peer-b", nonce, base_now).unwrap_err(),
            ProbeError::InFlight
        );

        let max_offset = timeout - 1;
        let resp_offset = (max_offset * resp_frac) / 100;
        let recv_extra = ((max_offset - resp_offset) * recv_frac) / 100;
        let resp_now = base_now + resp_offset;
        let recv_now = resp_now + recv_extra;

        let resp = respond(&peer_key, "peer-b", &req, &prober_key.verifying_key(), resp_now)
            .unwrap();
        prop_assert_eq!(prober.receive(&resp, recv_now), Ok(()));
        prop_assert!(!prober.in_flight("peer-b"));
        prop_assert_eq!(prober.in_flight_count(), 0);
        prop_assert_eq!(prober.fresh_evidence_count(recv_now), 1);

        let ev = prober.evidence("peer-b", recv_now).unwrap();
        prop_assert_eq!(ev.status, LinkStatus::Reachable);
        prop_assert_eq!(ev.observed_at, recv_now);
        prop_assert_eq!(ev.expires_at, recv_now.saturating_add(ttl));

        let obs = prober.observation(recv_now).unwrap();
        prop_assert_eq!(obs.observer, "peer-a");
        prop_assert_eq!(obs.scope, "scope-alpha");
        prop_assert_eq!(obs.observed_at, recv_now);
        prop_assert_eq!(obs.expires_at, ev.expires_at);
        prop_assert_eq!(obs.links.get("peer-b"), Some(&LinkStatus::Reachable));

        prop_assert!(prober.evidence("peer-b", ev.expires_at).is_none());
        prop_assert!(prober.observation(ev.expires_at).is_none());
    }

    #[test]
    fn respond_rejects_wrong_target_expired_and_tampered_signature(
        prober_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        base_now in 0u64..=1_000_000,
        timeout in 1u64..=1_000,
        flip_idx in 0usize..64,
    ) {
        let config = ProbeConfig {
            interval: 30,
            jitter: 5,
            timeout,
            ttl: 60,
        };
        let (prober_key, peer_key, mut prober) =
            make_single_peer_prober(prober_seed, peer_seed, config, base_now);

        let req = prober.start("peer-b", nonce, base_now).unwrap();

        prop_assert_eq!(
            respond(&peer_key, "peer-c", &req, &prober_key.verifying_key(), base_now).unwrap_err(),
            RespondError::NotForMe
        );
        prop_assert_eq!(
            respond(&peer_key, "peer-b", &req, &prober_key.verifying_key(), req.expires_at)
                .unwrap_err(),
            RespondError::Expired
        );

        let mut bad_sig_req = req;
        bad_sig_req.signature[flip_idx] ^= 0xFF;
        prop_assert_eq!(
            respond(&peer_key, "peer-b", &bad_sig_req, &prober_key.verifying_key(), base_now)
                .unwrap_err(),
            RespondError::BadSignature
        );
    }

    #[test]
    fn receive_rejects_mutated_fields_bad_time_late_and_bad_signature(
        prober_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        base_now in 10u64..=1_000_000,
        timeout in 2u64..=1_000,
        flip_idx in 0usize..64,
    ) {
        let config = ProbeConfig {
            interval: 30,
            jitter: 5,
            timeout,
            ttl: 60,
        };
        let (prober_key, peer_key, mut prober) =
            make_single_peer_prober(prober_seed, peer_seed, config, base_now);

        let req = prober.start("peer-b", nonce, base_now).unwrap();
        let valid_resp =
            respond(&peer_key, "peer-b", &req, &prober_key.verifying_key(), base_now + 1).unwrap();

        let mut wrong_prober = valid_resp.clone();
        wrong_prober.prober = "peer-z".to_owned();
        prop_assert_eq!(prober.receive(&wrong_prober, base_now + 1), Err(ProbeError::WrongProber));

        let mut wrong_scope = valid_resp.clone();
        wrong_scope.scope = "scope-beta".to_owned();
        prop_assert_eq!(prober.receive(&wrong_scope, base_now + 1), Err(ProbeError::WrongScope));

        let mut wrong_nonce = valid_resp.clone();
        wrong_nonce.nonce[0] ^= 0x01;
        prop_assert_eq!(prober.receive(&wrong_nonce, base_now + 1), Err(ProbeError::WrongNonce));

        let mut wrong_req = valid_resp.clone();
        wrong_req.request_digest[0] ^= 0x01;
        prop_assert_eq!(prober.receive(&wrong_req, base_now + 1), Err(ProbeError::WrongRequest));

        prop_assert_eq!(
            prober.receive(&valid_resp, req.expires_at),
            Err(ProbeError::Late)
        );
        prop_assert_eq!(
            prober.receive(&valid_resp, base_now),
            Err(ProbeError::BadTime)
        );

        let mut bad_sig = valid_resp;
        bad_sig.signature[flip_idx] ^= 0xFF;
        prop_assert_eq!(
            prober.receive(&bad_sig, base_now + 1),
            Err(ProbeError::BadSignature)
        );
    }

    #[test]
    fn expire_marks_timed_out_probes_unreachable_and_disable_clears_state(
        prober_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        base_now in 0u64..=1_000_000,
        timeout in 1u64..=1_000,
        ttl in 1u64..=10_000,
    ) {
        let config = ProbeConfig {
            interval: 30,
            jitter: 5,
            timeout,
            ttl,
        };
        let (_prober_key, _peer_key, mut prober) =
            make_single_peer_prober(prober_seed, peer_seed, config, base_now);

        let req = prober.start("peer-b", nonce, base_now).unwrap();
        let expired = prober.expire(req.expires_at);
        prop_assert_eq!(expired, vec!["peer-b".to_owned()]);
        prop_assert_eq!(prober.in_flight_count(), 0);

        let ev = prober.evidence("peer-b", req.expires_at).unwrap();
        prop_assert_eq!(ev.status, LinkStatus::Unreachable);
        prop_assert_eq!(ev.observed_at, req.expires_at);
        prop_assert_eq!(ev.expires_at, req.expires_at.saturating_add(ttl));

        prober.disable();
        prop_assert!(!prober.is_enabled());
        prop_assert_eq!(prober.peer_count(), 1);
        prop_assert_eq!(prober.fresh_evidence_count(req.expires_at), 0);
        prop_assert!(prober.due(req.expires_at).is_empty());
        prop_assert_eq!(
            prober.start("peer-b", nonce, req.expires_at).unwrap_err(),
            ProbeError::Disabled
        );

        let resume_at = req.expires_at.saturating_add(10);
        prober.enable(resume_at);
        prop_assert!(prober.is_enabled());
        prop_assert_eq!(prober.due(resume_at), vec!["peer-b".to_owned()]);
    }
}

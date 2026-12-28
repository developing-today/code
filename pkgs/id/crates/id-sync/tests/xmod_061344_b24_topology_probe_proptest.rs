//! Property-based invariant tests for `id_sync::federation::slices::b24_topology_probe`.
//!
//! Refs #10265, #9110.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b23_routing_state::LinkStatus;
use id_sync::federation::slices::b24_topology_probe::{
    ConfigError, Evidence, ProbeConfig, ProbeError, Prober, REQUEST_DOMAIN, RESPONSE_DOMAIN,
    RespondError, respond,
};
use proptest::prelude::*;

fn make_prober(
    prober_seed: [u8; 32],
    peer_seed: [u8; 32],
    config: ProbeConfig,
    now: u64,
) -> Result<(Prober, SigningKey, SigningKey), ConfigError> {
    let prober_key = SigningKey::from_bytes(&prober_seed);
    let peer_key = SigningKey::from_bytes(&peer_seed);
    let mut peers = BTreeMap::new();
    peers.insert("peer-b".to_owned(), peer_key.verifying_key());
    let prober = Prober::new(
        "peer-a".to_owned(),
        prober_key.clone(),
        "scope-main".to_owned(),
        config,
        peers,
        now,
    )?;
    Ok((prober, prober_key, peer_key))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_config_rejects_self_probe_and_zero_timeout_or_ttl(
        seed in any::<[u8; 32]>(),
        interval in 0u64..=1000u64,
        jitter in 0u64..=1000u64,
        timeout in 0u64..=5u64,
        ttl in 0u64..=5u64,
        include_self in any::<bool>(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let mut peers = BTreeMap::new();
        if include_self {
            peers.insert("me".to_owned(), key.verifying_key());
        } else {
            peers.insert("other".to_owned(), key.verifying_key());
        }
        let cfg = ProbeConfig {
            interval,
            jitter,
            timeout,
            ttl,
        };
        let res = Prober::new("me".to_owned(), key, "s".to_owned(), cfg, peers, 100);
        if include_self {
            prop_assert_eq!(res.err(), Some(ConfigError::SelfProbe));
        } else if timeout == 0 || ttl == 0 {
            prop_assert_eq!(res.err(), Some(ConfigError::ZeroDuration));
        } else {
            prop_assert!(res.is_ok());
        }
    }

    #[test]
    fn prop_full_probe_roundtrip_updates_evidence_and_observation_expiry(
        prober_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        interval in 1u64..=1000u64,
        jitter in 0u64..=1000u64,
        timeout in 2u64..=500u64,
        ttl in 1u64..=5000u64,
        start_time in 0u64..=100_000u64,
        resp_delay in 0u64..=500u64,
        recv_extra in 0u64..=500u64,
    ) {
        let cfg = ProbeConfig {
            interval,
            jitter,
            timeout,
            ttl,
        };
        let Ok((mut prober, prober_key, peer_key)) =
            make_prober(prober_seed, peer_seed, cfg, start_time)
        else {
            prop_assert!(false, "valid config must construct prober");
            return Ok(());
        };

        prop_assert_eq!(prober.due(start_time), vec!["peer-b".to_owned()]);
        let Ok(req) = prober.start("peer-b", nonce, start_time) else {
            prop_assert!(false, "start must succeed");
            return Ok(());
        };

        prop_assert!(req.preimage().starts_with(REQUEST_DOMAIN));
        prop_assert_eq!(req.expires_at, start_time.saturating_add(timeout));
        prop_assert!(prober.in_flight("peer-b"));
        prop_assert_eq!(prober.start("peer-b", nonce, start_time), Err(ProbeError::InFlight));
        prop_assert_eq!(prober.start("unknown", nonce, start_time), Err(ProbeError::UnknownPeer));

        let resp_time = start_time.saturating_add(resp_delay % timeout);
        let Ok(resp) = respond(&peer_key, "peer-b", &req, &prober_key.verifying_key(), resp_time)
        else {
            prop_assert!(false, "respond before timeout must succeed");
            return Ok(());
        };
        prop_assert!(resp.preimage().starts_with(RESPONSE_DOMAIN));
        prop_assert_eq!(resp.request_digest, req.digest());

        let max_extra = timeout.saturating_sub(1).saturating_sub(resp_delay % timeout);
        let recv_time = resp_time.saturating_add(recv_extra % max_extra.saturating_add(1));

        prop_assert_eq!(prober.receive(&resp, recv_time), Ok(()));
        prop_assert!(!prober.in_flight("peer-b"));

        let expected_ev = Evidence {
            status: LinkStatus::Reachable,
            observed_at: recv_time,
            expires_at: recv_time.saturating_add(ttl),
        };
        prop_assert_eq!(prober.evidence("peer-b", recv_time), Some(expected_ev));
        prop_assert_eq!(prober.evidence("peer-b", expected_ev.expires_at), None);
        prop_assert_eq!(expected_ev.remaining_ttl(recv_time), ttl);
        prop_assert_eq!(expected_ev.remaining_ttl(expected_ev.expires_at), 0);

        if let Some(obs) = prober.observation(recv_time) {
            prop_assert_eq!(obs.observer, "peer-a");
            prop_assert_eq!(obs.scope, "scope-main");
            prop_assert_eq!(obs.observed_at, recv_time);
            prop_assert_eq!(obs.expires_at, expected_ev.expires_at);
            prop_assert_eq!(obs.links.get("peer-b"), Some(&LinkStatus::Reachable));
        } else {
            prop_assert!(false, "expected Some(RouteObservation)");
        }
        prop_assert_eq!(prober.observation(expected_ev.expires_at), None);
    }

    #[test]
    fn prop_respond_enforces_target_signature_and_expiry_precedence(
        prober_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        sig_idx in 0usize..64usize,
        flip_mask in 1u8..=255u8,
    ) {
        let cfg = ProbeConfig {
            interval: 30,
            jitter: 10,
            timeout: 20,
            ttl: 60,
        };
        let Ok((mut prober, prober_key, peer_key)) = make_prober(prober_seed, peer_seed, cfg, 100)
        else {
            return Ok(());
        };
        let Ok(req) = prober.start("peer-b", nonce, 100) else {
            return Ok(());
        };

        // 1. Wrong responder -> NotForMe (even if expired)
        prop_assert_eq!(
            respond(&peer_key, "peer-c", &req, &prober_key.verifying_key(), 500),
            Err(RespondError::NotForMe)
        );

        // 2. Corrupted signature -> BadSignature (even if expired)
        let mut bad_sig = req.clone();
        if let Some(slot) = bad_sig.signature.get_mut(sig_idx) {
            *slot ^= flip_mask;
        }
        prop_assert_eq!(
            respond(&peer_key, "peer-b", &bad_sig, &prober_key.verifying_key(), 500),
            Err(RespondError::BadSignature)
        );

        // 3. Expired at or after expires_at -> Expired
        prop_assert_eq!(
            respond(&peer_key, "peer-b", &req, &prober_key.verifying_key(), req.expires_at),
            Err(RespondError::Expired)
        );
    }

    #[test]
    fn prop_receive_rejects_every_tamper_variant_without_clearing_in_flight(
        prober_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        sig_idx in 0usize..64usize,
        flip_mask in 1u8..=255u8,
    ) {
        let cfg = ProbeConfig {
            interval: 30,
            jitter: 5,
            timeout: 20,
            ttl: 60,
        };
        let Ok((mut prober, prober_key, peer_key)) = make_prober(prober_seed, peer_seed, cfg, 100)
        else {
            return Ok(());
        };
        let Ok(req) = prober.start("peer-b", nonce, 100) else {
            return Ok(());
        };
        let Ok(valid) = respond(&peer_key, "peer-b", &req, &prober_key.verifying_key(), 105) else {
            return Ok(());
        };

        // Unsolicited responder
        let mut r = valid.clone();
        r.responder = "peer-z".to_owned();
        prop_assert_eq!(prober.receive(&r, 110), Err(ProbeError::Unsolicited));

        // Wrong prober
        let mut r = valid.clone();
        r.prober = "other-prober".to_owned();
        prop_assert_eq!(prober.receive(&r, 110), Err(ProbeError::WrongProber));

        // Wrong scope
        let mut r = valid.clone();
        r.scope = "other-scope".to_owned();
        prop_assert_eq!(prober.receive(&r, 110), Err(ProbeError::WrongScope));

        // Wrong nonce
        let mut r = valid.clone();
        r.nonce[0] ^= 1;
        prop_assert_eq!(prober.receive(&r, 110), Err(ProbeError::WrongNonce));

        // Wrong request digest
        let mut r = valid.clone();
        r.request_digest[0] ^= 1;
        prop_assert_eq!(prober.receive(&r, 110), Err(ProbeError::WrongRequest));

        // Late (now >= expires_at)
        prop_assert_eq!(prober.receive(&valid, req.expires_at), Err(ProbeError::Late));

        // BadTime (responded_at < sent_at or responded_at > now)
        let mut r = valid.clone();
        r.responded_at = 99;
        prop_assert_eq!(prober.receive(&r, 110), Err(ProbeError::BadTime));
        prop_assert_eq!(prober.receive(&valid, 104), Err(ProbeError::BadTime));

        // BadSignature
        let mut r = valid.clone();
        if let Some(slot) = r.signature.get_mut(sig_idx) {
            *slot ^= flip_mask;
        }
        prop_assert_eq!(prober.receive(&r, 110), Err(ProbeError::BadSignature));

        // Refusals changed nothing: probe is still in flight and no evidence recorded
        prop_assert!(prober.in_flight("peer-b"));
        prop_assert_eq!(prober.evidence("peer-b", 110), None);
    }

    #[test]
    fn prop_expire_marks_unreachable_and_disable_rolls_back_all_state(
        prober_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        timeout in 1u64..=100u64,
        ttl in 1u64..=200u64,
    ) {
        let cfg = ProbeConfig {
            interval: 30,
            jitter: 5,
            timeout,
            ttl,
        };
        let Ok((mut prober, _, _)) = make_prober(prober_seed, peer_seed, cfg, 100) else {
            return Ok(());
        };
        let Ok(req) = prober.start("peer-b", nonce, 100) else {
            return Ok(());
        };

        // Before timeout -> nothing expired
        prop_assert!(prober.expire(req.expires_at.saturating_sub(1)).is_empty());
        prop_assert!(prober.in_flight("peer-b"));

        // At timeout -> marked unreachable with observed_at == req.expires_at
        prop_assert_eq!(prober.expire(req.expires_at), vec!["peer-b".to_owned()]);
        prop_assert!(!prober.in_flight("peer-b"));
        prop_assert_eq!(
            prober.evidence("peer-b", req.expires_at),
            Some(Evidence {
                status: LinkStatus::Unreachable,
                observed_at: req.expires_at,
                expires_at: req.expires_at.saturating_add(ttl),
            })
        );

        // Disable rolls back in_flight and evidence, keeps configured peers
        prober.disable();
        prop_assert!(!prober.is_enabled());
        prop_assert_eq!(prober.peer_count(), 1);
        prop_assert!(prober.due(req.expires_at.saturating_add(1000)).is_empty());
        prop_assert_eq!(prober.observation(req.expires_at), None);
        prop_assert_eq!(prober.start("peer-b", nonce, 500), Err(ProbeError::Disabled));

        // Re-enable makes peer immediately due at resume time
        prober.enable(500);
        prop_assert!(prober.is_enabled());
        prop_assert_eq!(prober.due(500), vec!["peer-b".to_owned()]);
    }
}

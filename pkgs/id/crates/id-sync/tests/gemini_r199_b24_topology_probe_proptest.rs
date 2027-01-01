//! Property-based tests for `id_sync::federation::slices::b24_topology_probe`
//! nonce-bound signed probe request/response verification, evidence TTLs,
//! timeout expiry, and rollback semantics (Run 199, Refs #10265, Refs #9110).

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b23_routing_state::LinkStatus;
use id_sync::federation::slices::b24_topology_probe::{
    ConfigError, Evidence, ProbeConfig, ProbeError, Prober, REQUEST_DOMAIN, RESPONSE_DOMAIN,
    RespondError, respond,
};
use proptest::prelude::*;

#[test]
fn probe_domains_and_error_labels_are_stable_and_non_empty() {
    assert_eq!(REQUEST_DOMAIN, b"id-sync/b24-probe-request/v1");
    assert_eq!(RESPONSE_DOMAIN, b"id-sync/b24-probe-response/v1");

    for err in [
        RespondError::NotForMe,
        RespondError::BadSignature,
        RespondError::Expired,
    ] {
        assert!(!err.as_str().is_empty());
    }
    for err in [
        ProbeError::Disabled,
        ProbeError::UnknownPeer,
        ProbeError::InFlight,
        ProbeError::Unsolicited,
        ProbeError::WrongProber,
        ProbeError::WrongScope,
        ProbeError::WrongNonce,
        ProbeError::WrongRequest,
        ProbeError::BadTime,
        ProbeError::Late,
        ProbeError::BadSignature,
    ] {
        assert!(!err.as_str().is_empty());
    }
    for err in [ConfigError::SelfProbe, ConfigError::ZeroDuration] {
        assert!(!err.as_str().is_empty());
    }
}

proptest! {
    #[test]
    fn evidence_freshness_and_remaining_ttl_invariants(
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
        prop_assert_eq!(ev.is_fresh(now), now < expires_at);
        prop_assert_eq!(ev.remaining_ttl(now), expires_at.saturating_sub(now));
    }

    #[test]
    fn prober_config_rejects_self_probe_and_zero_durations(
        seed in any::<[u8; 32]>(),
        interval in 0u64..1000u64,
        jitter in 0u64..1000u64,
        timeout in 1u64..1000u64,
        ttl in 1u64..1000u64,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let vk = key.verifying_key();

        let mut self_peers = BTreeMap::new();
        self_peers.insert("node-me".to_owned(), vk);
        let good_cfg = ProbeConfig {
            interval,
            jitter,
            timeout,
            ttl,
        };
        prop_assert_eq!(
            Prober::new("node-me".to_owned(), key.clone(), "scope-a".to_owned(), good_cfg, self_peers, 0)
                .err(),
            Some(ConfigError::SelfProbe)
        );

        let mut peers = BTreeMap::new();
        peers.insert("peer-1".to_owned(), vk);
        let zero_timeout = ProbeConfig { timeout: 0, ..good_cfg };
        prop_assert_eq!(
            Prober::new("node-me".to_owned(), key.clone(), "scope-a".to_owned(), zero_timeout, peers.clone(), 0)
                .err(),
            Some(ConfigError::ZeroDuration)
        );
        let zero_ttl = ProbeConfig { ttl: 0, ..good_cfg };
        prop_assert_eq!(
            Prober::new("node-me".to_owned(), key, "scope-a".to_owned(), zero_ttl, peers, 0)
                .err(),
            Some(ConfigError::ZeroDuration)
        );
    }

    #[test]
    fn signed_probe_roundtrip_tamper_rejection_and_observation_invariants(
        prober_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        scope in "[a-z0-9_-]{1,16}",
        now in 0u64..1_000_000u64,
        timeout in 2u64..500u64,
        ttl in 10u64..1000u64,
        interval in 1u64..500u64,
        jitter in 0u64..100u64,
    ) {
        let prober_key = SigningKey::from_bytes(&prober_seed);
        let peer_key = SigningKey::from_bytes(&peer_seed);
        let mut peers = BTreeMap::new();
        peers.insert("peer-1".to_owned(), peer_key.verifying_key());

        let cfg = ProbeConfig {
            interval,
            jitter,
            timeout,
            ttl,
        };
        let mut prober = Prober::new(
            "node-me".to_owned(),
            prober_key.clone(),
            scope.clone(),
            cfg,
            peers,
            now,
        )
        .map_err(|e| TestCaseError::fail(format!("Prober::new failed: {e:?}")))?;

        prop_assert!(prober.is_enabled());
        prop_assert_eq!(prober.peer_count(), 1);
        prop_assert_eq!(prober.due(now), vec!["peer-1".to_owned()]);
        prop_assert_eq!(prober.start("unknown-peer", nonce, now), Err(ProbeError::UnknownPeer));

        let req = prober
            .start("peer-1", nonce, now)
            .map_err(|e| TestCaseError::fail(format!("start failed: {e:?}")))?;
        prop_assert!(prober.in_flight("peer-1"));
        prop_assert_eq!(prober.in_flight_count(), 1);
        prop_assert_eq!(prober.start("peer-1", nonce, now), Err(ProbeError::InFlight));

        // Responder refuses wrong target, expired request, or tampered signature.
        prop_assert_eq!(
            respond(&peer_key, "other-peer", &req, &prober_key.verifying_key(), now),
            Err(RespondError::NotForMe)
        );
        prop_assert_eq!(
            respond(&peer_key, "peer-1", &req, &prober_key.verifying_key(), req.expires_at),
            Err(RespondError::Expired)
        );
        let mut bad_req = req.clone();
        bad_req.signature[0] ^= 0xFF;
        prop_assert_eq!(
            respond(&peer_key, "peer-1", &bad_req, &prober_key.verifying_key(), now),
            Err(RespondError::BadSignature)
        );

        let resp_time = now + 1;
        let resp = respond(&peer_key, "peer-1", &req, &prober_key.verifying_key(), resp_time)
            .map_err(|e| TestCaseError::fail(format!("respond failed: {e:?}")))?;

        // Prober rejects tampered nonce, digest, scope, prober, bad time, late, or bad signature without mutating state.
        let mut bad_nonce = resp.clone();
        bad_nonce.nonce[0] ^= 0x01;
        prop_assert_eq!(prober.receive(&bad_nonce, resp_time), Err(ProbeError::WrongNonce));

        let mut bad_digest = resp.clone();
        bad_digest.request_digest[0] ^= 0x01;
        prop_assert_eq!(prober.receive(&bad_digest, resp_time), Err(ProbeError::WrongRequest));

        let mut bad_scope = resp.clone();
        bad_scope.scope = format!("{scope}-other");
        prop_assert_eq!(prober.receive(&bad_scope, resp_time), Err(ProbeError::WrongScope));

        let mut bad_sig = resp.clone();
        bad_sig.signature[0] ^= 0x01;
        prop_assert_eq!(prober.receive(&bad_sig, resp_time), Err(ProbeError::BadSignature));

        prop_assert_eq!(prober.receive(&resp, req.expires_at), Err(ProbeError::Late));
        prop_assert_eq!(prober.receive(&resp, now), Err(ProbeError::BadTime));
        prop_assert!(prober.in_flight("peer-1"));

        // Valid response is accepted and records Reachable evidence for TTL.
        prober
            .receive(&resp, resp_time)
            .map_err(|e| TestCaseError::fail(format!("receive failed: {e:?}")))?;
        prop_assert!(!prober.in_flight("peer-1"));
        prop_assert_eq!(prober.fresh_evidence_count(resp_time), 1);

        let ev = prober
            .evidence("peer-1", resp_time)
            .ok_or_else(|| TestCaseError::fail("expected fresh evidence"))?;
        prop_assert_eq!(ev.status, LinkStatus::Reachable);
        prop_assert_eq!(ev.expires_at, resp_time + ttl);
        prop_assert!(prober.evidence("peer-1", resp_time + ttl).is_none());

        let obs = prober
            .observation(resp_time)
            .ok_or_else(|| TestCaseError::fail("expected route observation"))?;
        prop_assert_eq!(obs.observer.as_str(), "node-me");
        prop_assert_eq!(obs.scope, scope);
        prop_assert_eq!(obs.links.get("peer-1").copied(), Some(LinkStatus::Reachable));

        // Disable drops all probe-derived state while preserving peer count.
        prober.disable();
        prop_assert!(!prober.is_enabled());
        prop_assert_eq!(prober.peer_count(), 1);
        prop_assert!(prober.evidence("peer-1", resp_time).is_none());
        prop_assert!(prober.observation(resp_time).is_none());
        prop_assert_eq!(prober.start("peer-1", nonce, resp_time), Err(ProbeError::Disabled));

        // Enable makes peers due again immediately.
        prober.enable(resp_time + 1);
        prop_assert!(prober.is_enabled());
        prop_assert_eq!(prober.due(resp_time + 1), vec!["peer-1".to_owned()]);
    }

    #[test]
    fn expire_marks_timed_out_probes_unreachable(
        prober_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        now in 0u64..1_000_000u64,
        timeout in 1u64..200u64,
        ttl in 10u64..500u64,
    ) {
        let prober_key = SigningKey::from_bytes(&prober_seed);
        let peer_key = SigningKey::from_bytes(&peer_seed);
        let mut peers = BTreeMap::new();
        peers.insert("peer-1".to_owned(), peer_key.verifying_key());

        let mut prober = Prober::new(
            "node-me".to_owned(),
            prober_key,
            "scope-x".to_owned(),
            ProbeConfig {
                interval: 10,
                jitter: 5,
                timeout,
                ttl,
            },
            peers,
            now,
        )
        .map_err(|e| TestCaseError::fail(format!("Prober::new failed: {e:?}")))?;

        let req = prober
            .start("peer-1", nonce, now)
            .map_err(|e| TestCaseError::fail(format!("start failed: {e:?}")))?;
        prop_assert!(prober.expire(req.expires_at - 1).is_empty());
        prop_assert_eq!(prober.expire(req.expires_at), vec!["peer-1".to_owned()]);
        prop_assert!(!prober.in_flight("peer-1"));

        let ev = prober
            .evidence("peer-1", req.expires_at)
            .ok_or_else(|| TestCaseError::fail("expected unreachable evidence"))?;
        prop_assert_eq!(ev.status, LinkStatus::Unreachable);
    }
}

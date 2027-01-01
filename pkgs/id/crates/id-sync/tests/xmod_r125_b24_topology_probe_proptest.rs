//! Property-based tests for `federation::slices::b24_topology_probe`
//! (Refs #10265, #4406).

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b23_routing_state::LinkStatus;
use id_sync::federation::slices::b24_topology_probe::{
    ConfigError, ProbeConfig, ProbeError, Prober, REQUEST_DOMAIN, RESPONSE_DOMAIN, RespondError,
    respond,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn prop_prober_config_validation_self_probe_and_zero_duration(
        seed in any::<[u8; 32]>(),
        interval in 0u64..1000,
        jitter in 0u64..1000,
        timeout in 1u64..1000,
        ttl in 1u64..1000,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let vk = key.verifying_key();

        // Self-probe rejected.
        let mut self_peers = BTreeMap::new();
        self_peers.insert("node-a".to_owned(), vk);
        let cfg = ProbeConfig {
            interval,
            jitter,
            timeout,
            ttl,
        };
        prop_assert_eq!(
            Prober::new("node-a".to_owned(), key.clone(), "scope/1".to_owned(), cfg, self_peers, 0)
                .err(),
            Some(ConfigError::SelfProbe)
        );

        // Zero timeout or zero ttl rejected.
        let mut peers = BTreeMap::new();
        peers.insert("node-b".to_owned(), vk);
        let zero_timeout = ProbeConfig { timeout: 0, ..cfg };
        prop_assert_eq!(
            Prober::new("node-a".to_owned(), key.clone(), "scope/1".to_owned(), zero_timeout, peers.clone(), 0)
                .err(),
            Some(ConfigError::ZeroDuration)
        );
        let zero_ttl = ProbeConfig { ttl: 0, ..cfg };
        prop_assert_eq!(
            Prober::new("node-a".to_owned(), key, "scope/1".to_owned(), zero_ttl, peers, 0)
                .err(),
            Some(ConfigError::ZeroDuration)
        );
    }

    #[test]
    fn prop_probe_roundtrip_evidence_observation_and_disable_rollback(
        prober_seed in any::<[u8; 32]>(),
        responder_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        scope in "[a-z0-9/_-]{1,16}",
        interval in 10u64..1000,
        jitter in 0u64..500,
        timeout in 2u64..500,
        ttl in 1u64..500,
        t0 in 10u64..10_000,
    ) {
        let prober_key = SigningKey::from_bytes(&prober_seed);
        let prober_vk = prober_key.verifying_key();
        let responder_key = SigningKey::from_bytes(&responder_seed);
        let responder_vk = responder_key.verifying_key();

        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), responder_vk);
        let cfg = ProbeConfig {
            interval,
            jitter,
            timeout,
            ttl,
        };
        let Ok(mut prober) = Prober::new("peer-a".to_owned(), prober_key, scope.clone(), cfg, peers, t0) else {
            return Err(TestCaseError::fail("expected valid Prober"));
        };

        prop_assert!(prober.is_enabled());
        prop_assert_eq!(prober.peer_count(), 1);
        prop_assert_eq!(prober.due(t0), vec!["peer-b".to_owned()]);
        prop_assert!(prober.observation(t0).is_none());

        // Start probe.
        let Ok(req) = prober.start("peer-b", nonce, t0) else {
            return Err(TestCaseError::fail("expected probe start"));
        };
        prop_assert!(req.preimage().starts_with(REQUEST_DOMAIN));
        prop_assert!(prober.in_flight("peer-b"));
        prop_assert_eq!(prober.in_flight_count(), 1);
        prop_assert_eq!(prober.start("peer-b", nonce, t0), Err(ProbeError::InFlight));
        prop_assert_eq!(prober.start("unknown", nonce, t0), Err(ProbeError::UnknownPeer));

        // Responder error paths.
        prop_assert_eq!(
            respond(&responder_key, "wrong-peer", &req, &prober_vk, t0 + 1),
            Err(RespondError::NotForMe)
        );
        let mut bad_req = req.clone();
        bad_req.signature[0] ^= 0xFF;
        prop_assert_eq!(
            respond(&responder_key, "peer-b", &bad_req, &prober_vk, t0 + 1),
            Err(RespondError::BadSignature)
        );
        prop_assert_eq!(
            respond(&responder_key, "peer-b", &req, &prober_vk, t0 + timeout),
            Err(RespondError::Expired)
        );

        // Valid response at t1 = t0 + 1.
        let t1 = t0 + 1;
        let Ok(resp) = respond(&responder_key, "peer-b", &req, &prober_vk, t1) else {
            return Err(TestCaseError::fail("expected valid ProbeResponse"));
        };
        prop_assert!(resp.preimage().starts_with(RESPONSE_DOMAIN));
        prop_assert!(prober.receive(&resp, t1).is_ok());
        prop_assert!(!prober.in_flight("peer-b"));
        prop_assert_eq!(prober.fresh_evidence_count(t1), 1);

        let Some(ev) = prober.evidence("peer-b", t1) else {
            return Err(TestCaseError::fail("expected fresh evidence"));
        };
        prop_assert_eq!(ev.status, LinkStatus::Reachable);
        prop_assert!(ev.is_fresh(t1));
        prop_assert_eq!(ev.remaining_ttl(t1), ttl);

        let Some(obs) = prober.observation(t1) else {
            return Err(TestCaseError::fail("expected RouteObservation"));
        };
        prop_assert_eq!(obs.observer, "peer-a");
        prop_assert_eq!(obs.scope, scope);
        prop_assert_eq!(obs.links.get("peer-b").copied(), Some(LinkStatus::Reachable));

        // Evidence expires at t1 + ttl.
        prop_assert!(prober.evidence("peer-b", t1 + ttl).is_none());
        prop_assert!(prober.observation(t1 + ttl).is_none());

        // Disable rollback clears evidence and rejects start; enable restores.
        prober.disable();
        prop_assert!(!prober.is_enabled());
        prop_assert!(prober.due(t1).is_empty());
        prop_assert_eq!(prober.start("peer-b", nonce, t1), Err(ProbeError::Disabled));
        prober.enable(t1 + 5);
        prop_assert!(prober.is_enabled());
        prop_assert_eq!(prober.due(t1 + 5), vec!["peer-b".to_owned()]);
    }

    #[test]
    fn prop_receive_refusals_change_nothing_and_expire_marks_unreachable(
        prober_seed in any::<[u8; 32]>(),
        responder_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        timeout in 5u64..500,
        ttl in 10u64..500,
        t0 in 100u64..10_000,
    ) {
        let prober_key = SigningKey::from_bytes(&prober_seed);
        let prober_vk = prober_key.verifying_key();
        let responder_key = SigningKey::from_bytes(&responder_seed);
        let responder_vk = responder_key.verifying_key();

        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), responder_vk);
        let cfg = ProbeConfig {
            interval: 60,
            jitter: 10,
            timeout,
            ttl,
        };
        let Ok(mut prober) = Prober::new("peer-a".to_owned(), prober_key, "s1".to_owned(), cfg, peers, t0) else {
            return Err(TestCaseError::fail("expected valid Prober"));
        };
        let Ok(req) = prober.start("peer-b", nonce, t0) else {
            return Err(TestCaseError::fail("expected probe start"));
        };
        let t1 = t0 + 1;
        let Ok(resp) = respond(&responder_key, "peer-b", &req, &prober_vk, t1) else {
            return Err(TestCaseError::fail("expected response"));
        };

        let mut wrong_prober = resp.clone();
        wrong_prober.prober = "other".to_owned();
        prop_assert_eq!(prober.receive(&wrong_prober, t1), Err(ProbeError::WrongProber));

        let mut wrong_scope = resp.clone();
        wrong_scope.scope = "s2".to_owned();
        prop_assert_eq!(prober.receive(&wrong_scope, t1), Err(ProbeError::WrongScope));

        let mut wrong_nonce = resp.clone();
        wrong_nonce.nonce[0] ^= 0x01;
        prop_assert_eq!(prober.receive(&wrong_nonce, t1), Err(ProbeError::WrongNonce));

        let mut wrong_req = resp.clone();
        wrong_req.request_digest[0] ^= 0x01;
        prop_assert_eq!(prober.receive(&wrong_req, t1), Err(ProbeError::WrongRequest));

        let mut bad_time = resp.clone();
        bad_time.responded_at = t0 - 1;
        prop_assert_eq!(prober.receive(&bad_time, t1), Err(ProbeError::BadTime));

        prop_assert_eq!(prober.receive(&resp, t0 + timeout), Err(ProbeError::Late));

        let mut bad_sig = resp;
        bad_sig.signature[0] ^= 0xFF;
        prop_assert_eq!(prober.receive(&bad_sig, t1), Err(ProbeError::BadSignature));

        // Still in flight and no evidence recorded after all refusals.
        prop_assert!(prober.in_flight("peer-b"));
        prop_assert!(prober.evidence("peer-b", t1).is_none());

        // Expire marks peer unreachable.
        let expired = prober.expire(t0 + timeout);
        prop_assert_eq!(expired, vec!["peer-b".to_owned()]);
        prop_assert!(!prober.in_flight("peer-b"));
        let Some(ev) = prober.evidence("peer-b", t0 + timeout) else {
            return Err(TestCaseError::fail("expected unreachable evidence"));
        };
        prop_assert_eq!(ev.status, LinkStatus::Unreachable);
    }
}

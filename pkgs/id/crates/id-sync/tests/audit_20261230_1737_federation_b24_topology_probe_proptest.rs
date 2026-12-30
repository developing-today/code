//! Property-based tests for [`id_sync::federation::slices::b24_topology_probe`].
//!
//! Covers [`Prober`] configuration validation, nonce-bound [`ProbeRequest`] and
//! [`ProbeResponse`] verification, refusal invariance across tamper paths,
//! timeout [`Prober::expire`] marking peers unreachable, [`RouteObservation`]
//! minimum-expiry bounds, and [`Prober::disable`]/[`Prober::enable`] rollback.

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b23_routing_state::LinkStatus;
use id_sync::federation::slices::b24_topology_probe::{
    ConfigError, ProbeConfig, ProbeError, Prober, RespondError, respond,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prober_rejects_invalid_config_and_verifies_nonce_bound_roundtrip(
        prober_seed in any::<[u8; 32]>(),
        peer_a_seed in any::<[u8; 32]>(),
        peer_b_seed in any::<[u8; 32]>(),
        nonce_a in any::<[u8; 32]>(),
        nonce_b in any::<[u8; 32]>(),
        start_at in 100_u64..=5_000_u64,
        timeout in 5_u64..=100_u64,
        ttl in 10_u64..=500_u64,
        jitter in 0_u64..=50_u64,
    ) {
        prop_assume!(nonce_a != nonce_b);

        let prober_key = SigningKey::from_bytes(&prober_seed);
        let peer_a_key = SigningKey::from_bytes(&peer_a_seed);
        let peer_b_key = SigningKey::from_bytes(&peer_b_seed);

        let mut self_peers = BTreeMap::new();
        self_peers.insert("node-me".to_owned(), prober_key.verifying_key());
        let cfg = ProbeConfig {
            interval: 60,
            jitter,
            timeout,
            ttl,
        };
        prop_assert_eq!(
            Prober::new(
                "node-me".to_owned(),
                prober_key.clone(),
                "scope-main".to_owned(),
                cfg,
                self_peers,
                start_at,
            )
            .err(),
            Some(ConfigError::SelfProbe)
        );

        let mut peers = BTreeMap::new();
        peers.insert("peer-a".to_owned(), peer_a_key.verifying_key());
        peers.insert("peer-b".to_owned(), peer_b_key.verifying_key());

        let zero_timeout = ProbeConfig { timeout: 0, ..cfg };
        prop_assert_eq!(
            Prober::new(
                "node-me".to_owned(),
                prober_key.clone(),
                "scope-main".to_owned(),
                zero_timeout,
                peers.clone(),
                start_at,
            )
            .err(),
            Some(ConfigError::ZeroDuration)
        );

        let zero_ttl = ProbeConfig { ttl: 0, ..cfg };
        prop_assert_eq!(
            Prober::new(
                "node-me".to_owned(),
                prober_key.clone(),
                "scope-main".to_owned(),
                zero_ttl,
                peers.clone(),
                start_at,
            )
            .err(),
            Some(ConfigError::ZeroDuration)
        );

        let mut prober = Prober::new(
            "node-me".to_owned(),
            prober_key.clone(),
            "scope-main".to_owned(),
            cfg,
            peers,
            start_at,
        )
        .map_err(|e| TestCaseError::fail(format!("valid prober failed: {}", e.as_str())))?;

        prop_assert_eq!(prober.peer_count(), 2);
        prop_assert_eq!(prober.due(start_at), vec!["peer-a".to_owned(), "peer-b".to_owned()]);
        prop_assert_eq!(
            prober.start("unknown", nonce_a, start_at),
            Err(ProbeError::UnknownPeer)
        );

        // Start probes for peer-a and peer-b.
        let req_a = prober
            .start("peer-a", nonce_a, start_at)
            .map_err(|e| TestCaseError::fail(format!("start peer-a failed: {}", e.as_str())))?;
        prop_assert!(prober.in_flight("peer-a"));
        prop_assert_eq!(prober.start("peer-a", nonce_b, start_at), Err(ProbeError::InFlight));

        let req_b = prober
            .start("peer-b", nonce_b, start_at + 1)
            .map_err(|e| TestCaseError::fail(format!("start peer-b failed: {}", e.as_str())))?;
        prop_assert_eq!(prober.in_flight_count(), 2);

        // Responder checks: wrong target, bad signature, expired request.
        prop_assert_eq!(
            respond(&peer_a_key, "peer-b", &req_a, &prober_key.verifying_key(), start_at + 1),
            Err(RespondError::NotForMe)
        );
        let mut tampered_req = req_a.clone();
        tampered_req.signature[0] ^= 0x01;
        prop_assert_eq!(
            respond(&peer_a_key, "peer-a", &tampered_req, &prober_key.verifying_key(), start_at + 1),
            Err(RespondError::BadSignature)
        );
        prop_assert_eq!(
            respond(&peer_a_key, "peer-a", &req_a, &prober_key.verifying_key(), req_a.expires_at),
            Err(RespondError::Expired)
        );

        // Valid response for peer-a at start_at + 2.
        let resp_at = start_at + 2;
        let resp_a = respond(&peer_a_key, "peer-a", &req_a, &prober_key.verifying_key(), resp_at)
            .map_err(|e| TestCaseError::fail(format!("respond failed: {}", e.as_str())))?;

        // Tampered responses are refused without clearing in-flight probe.
        let mut wrong_nonce = resp_a.clone();
        wrong_nonce.nonce[0] ^= 0xFF;
        prop_assert_eq!(prober.receive(&wrong_nonce, resp_at), Err(ProbeError::WrongNonce));

        let mut wrong_scope = resp_a.clone();
        wrong_scope.scope = "scope-other".to_owned();
        prop_assert_eq!(prober.receive(&wrong_scope, resp_at), Err(ProbeError::WrongScope));

        let mut wrong_prober = resp_a.clone();
        wrong_prober.prober = "other-prober".to_owned();
        prop_assert_eq!(prober.receive(&wrong_prober, resp_at), Err(ProbeError::WrongProber));

        let mut wrong_digest = resp_a.clone();
        wrong_digest.request_digest[0] ^= 0xFF;
        prop_assert_eq!(prober.receive(&wrong_digest, resp_at), Err(ProbeError::WrongRequest));

        let mut bad_sig = resp_a.clone();
        bad_sig.signature[0] ^= 0x01;
        prop_assert_eq!(prober.receive(&bad_sig, resp_at), Err(ProbeError::BadSignature));

        // Receiving earlier than responded_at triggers BadTime.
        prop_assert_eq!(prober.receive(&resp_a, resp_at - 1), Err(ProbeError::BadTime));
        // Receiving at or after timeout triggers Late.
        prop_assert_eq!(prober.receive(&resp_a, req_a.expires_at), Err(ProbeError::Late));
        prop_assert!(prober.in_flight("peer-a"));

        // Valid receive marks peer-a Reachable and clears in-flight.
        prop_assert_eq!(prober.receive(&resp_a, resp_at), Ok(()));
        prop_assert!(!prober.in_flight("peer-a"));
        prop_assert_eq!(prober.receive(&resp_a, resp_at), Err(ProbeError::Unsolicited));

        let Some(ev_a) = prober.evidence("peer-a", resp_at) else {
            return Err(TestCaseError::fail("peer-a evidence missing"));
        };
        prop_assert_eq!(ev_a.status, LinkStatus::Reachable);
        prop_assert_eq!(ev_a.observed_at, resp_at);
        prop_assert_eq!(ev_a.expires_at, resp_at.saturating_add(ttl));
        prop_assert!(ev_a.is_fresh(resp_at));
        prop_assert_eq!(ev_a.remaining_ttl(resp_at), ttl);

        // Expire peer-b after its timeout.
        let expired = prober.expire(req_b.expires_at);
        prop_assert_eq!(expired, vec!["peer-b".to_owned()]);
        prop_assert_eq!(prober.in_flight_count(), 0);

        let Some(ev_b) = prober.evidence("peer-b", req_b.expires_at) else {
            return Err(TestCaseError::fail("peer-b unreachable evidence missing"));
        };
        prop_assert_eq!(ev_b.status, LinkStatus::Unreachable);
        prop_assert_eq!(ev_b.observed_at, req_b.expires_at);

        // Observation at req_b.expires_at has min expiry across fresh evidence.
        if req_b.expires_at < ev_a.expires_at {
            let Some(obs) = prober.observation(req_b.expires_at) else {
                return Err(TestCaseError::fail("expected non-empty observation"));
            };
            prop_assert_eq!(obs.observer, "node-me");
            prop_assert_eq!(obs.scope, "scope-main");
            prop_assert_eq!(obs.expires_at, ev_a.expires_at.min(ev_b.expires_at));
            prop_assert_eq!(obs.links.get("peer-a"), Some(&LinkStatus::Reachable));
            prop_assert_eq!(obs.links.get("peer-b"), Some(&LinkStatus::Unreachable));
        }

        // Disable drops all evidence & in-flight state while keeping configured peers.
        prober.disable();
        prop_assert!(!prober.is_enabled());
        prop_assert_eq!(prober.peer_count(), 2);
        prop_assert_eq!(prober.fresh_evidence_count(resp_at), 0);
        prop_assert!(prober.observation(resp_at).is_none());
        prop_assert!(prober.due(req_b.expires_at + 1000).is_empty());
        prop_assert_eq!(
            prober.start("peer-a", nonce_a, req_b.expires_at + 1),
            Err(ProbeError::Disabled)
        );

        // Enable makes all configured peers due again at the given timestamp.
        let resume_at = req_b.expires_at + 100;
        prober.enable(resume_at);
        prop_assert!(prober.is_enabled());
        prop_assert_eq!(
            prober.due(resume_at),
            vec!["peer-a".to_owned(), "peer-b".to_owned()]
        );
    }
}

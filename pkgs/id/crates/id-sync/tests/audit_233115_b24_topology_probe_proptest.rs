//! Property-based tests for `id_sync::federation::slices::b24_topology_probe` (Run 211 audit, Refs #10265 #9110).

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b23_routing_state::LinkStatus;
use id_sync::federation::slices::b24_topology_probe::{
    ConfigError, Evidence, ProbeConfig, ProbeError, Prober, REQUEST_DOMAIN, RESPONSE_DOMAIN,
    RespondError, respond,
};
use proptest::prelude::*;
use proptest::test_runner::TestCaseError;

#[test]
fn domain_constants_and_error_labels_are_stable() {
    assert_eq!(REQUEST_DOMAIN, b"id-sync/b24-probe-request/v1");
    assert_eq!(RESPONSE_DOMAIN, b"id-sync/b24-probe-response/v1");
    assert_eq!(ConfigError::SelfProbe.as_str(), "self_probe");
    assert_eq!(ConfigError::ZeroDuration.as_str(), "zero_duration");
    assert_eq!(RespondError::NotForMe.as_str(), "not_for_me");
    assert_eq!(RespondError::BadSignature.as_str(), "bad_signature");
    assert_eq!(RespondError::Expired.as_str(), "expired");
    assert_eq!(ProbeError::Disabled.as_str(), "disabled");
    assert_eq!(ProbeError::UnknownPeer.as_str(), "unknown_peer");
    assert_eq!(ProbeError::InFlight.as_str(), "in_flight");
    assert_eq!(ProbeError::Unsolicited.as_str(), "unsolicited");
    assert_eq!(ProbeError::WrongProber.as_str(), "wrong_prober");
    assert_eq!(ProbeError::WrongScope.as_str(), "wrong_scope");
    assert_eq!(ProbeError::WrongNonce.as_str(), "wrong_nonce");
    assert_eq!(ProbeError::WrongRequest.as_str(), "wrong_request");
    assert_eq!(ProbeError::BadTime.as_str(), "bad_time");
    assert_eq!(ProbeError::Late.as_str(), "late");
    assert_eq!(ProbeError::BadSignature.as_str(), "bad_signature");
}

proptest! {
    #[test]
    fn evidence_freshness_and_remaining_ttl_boundaries(
        observed_at in any::<u64>(),
        expires_at in any::<u64>(),
        now in any::<u64>(),
        reachable in any::<bool>(),
    ) {
        let ev = Evidence {
            status: if reachable { LinkStatus::Reachable } else { LinkStatus::Unreachable },
            observed_at,
            expires_at,
        };
        prop_assert_eq!(ev.is_fresh(now), now < expires_at);
        prop_assert_eq!(ev.remaining_ttl(now), expires_at.saturating_sub(now));
        prop_assert!(!ev.is_fresh(expires_at));
        prop_assert_eq!(ev.remaining_ttl(expires_at), 0);
        prop_assert!(!ev.is_fresh(u64::MAX));
    }

    #[test]
    fn prober_new_rejects_self_probe_and_zero_durations(
        me_seed in any::<[u8; 32]>(),
        interval in any::<u64>(),
        jitter in any::<u64>(),
        timeout in 1_u64..10_000_u64,
        ttl in 1_u64..10_000_u64,
        now in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&me_seed);
        let mut self_peers = BTreeMap::new();
        self_peers.insert("node-a".to_owned(), key.verifying_key());

        let valid_cfg = ProbeConfig { interval, jitter, timeout, ttl };
        prop_assert_eq!(
            Prober::new("node-a".to_owned(), key.clone(), "s1".to_owned(), valid_cfg, self_peers, now).err(),
            Some(ConfigError::SelfProbe)
        );

        let zero_timeout = ProbeConfig { interval, jitter, timeout: 0, ttl };
        prop_assert_eq!(
            Prober::new("node-a".to_owned(), key.clone(), "s1".to_owned(), zero_timeout, BTreeMap::new(), now).err(),
            Some(ConfigError::ZeroDuration)
        );

        let zero_ttl = ProbeConfig { interval, jitter, timeout, ttl: 0 };
        prop_assert_eq!(
            Prober::new("node-a".to_owned(), key, "s1".to_owned(), zero_ttl, BTreeMap::new(), now).err(),
            Some(ConfigError::ZeroDuration)
        );
    }

    #[test]
    fn nonce_bound_probe_roundtrip_tamper_rejection_and_rollback(
        me_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        t0 in 0_u64..10_000_000_u64,
        interval in 1_u64..1_000_u64,
        jitter in 0_u64..500_u64,
        timeout in 2_u64..1_000_u64,
        ttl in 2_u64..5_000_u64,
    ) {
        let me_key = SigningKey::from_bytes(&me_seed);
        let peer_key = SigningKey::from_bytes(&peer_seed);
        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), peer_key.verifying_key());

        let cfg = ProbeConfig { interval, jitter, timeout, ttl };
        let Ok(mut prober) = Prober::new(
            "node-a".to_owned(),
            me_key.clone(),
            "scope-1".to_owned(),
            cfg,
            peers,
            t0,
        ) else {
            return Err(TestCaseError::fail("Prober::new failed on valid inputs"));
        };

        prop_assert!(prober.is_enabled());
        prop_assert_eq!(prober.peer_count(), 1);
        prop_assert_eq!(prober.in_flight_count(), 0);
        prop_assert_eq!(prober.due(t0), vec!["peer-b".to_owned()]);
        prop_assert!(prober.observation(t0).is_none());

        prop_assert_eq!(prober.start("unknown", nonce, t0).err(), Some(ProbeError::UnknownPeer));

        let Ok(req) = prober.start("peer-b", nonce, t0) else {
            return Err(TestCaseError::fail("Prober::start failed for configured peer"));
        };
        prop_assert!(prober.in_flight("peer-b"));
        prop_assert_eq!(prober.in_flight_count(), 1);
        prop_assert_eq!(prober.start("peer-b", nonce, t0).err(), Some(ProbeError::InFlight));

        // Responder checks: wrong target, expired, bad signature.
        prop_assert_eq!(
            respond(&peer_key, "wrong-peer", &req, &me_key.verifying_key(), t0).err(),
            Some(RespondError::NotForMe)
        );
        prop_assert_eq!(
            respond(&peer_key, "peer-b", &req, &me_key.verifying_key(), req.expires_at).err(),
            Some(RespondError::Expired)
        );
        let mut bad_req = req.clone();
        bad_req.signature[0] ^= 0xff;
        prop_assert_eq!(
            respond(&peer_key, "peer-b", &bad_req, &me_key.verifying_key(), t0).err(),
            Some(RespondError::BadSignature)
        );

        let respond_at = t0 + 1;
        let Ok(resp) = respond(&peer_key, "peer-b", &req, &me_key.verifying_key(), respond_at) else {
            return Err(TestCaseError::fail("respond failed on valid probe"));
        };

        // Tamper checks must refuse and keep in-flight state intact.
        let mut wrong_prober = resp.clone();
        wrong_prober.prober = "other".to_owned();
        prop_assert_eq!(prober.receive(&wrong_prober, respond_at), Err(ProbeError::WrongProber));

        let mut wrong_scope = resp.clone();
        wrong_scope.scope = "other-scope".to_owned();
        prop_assert_eq!(prober.receive(&wrong_scope, respond_at), Err(ProbeError::WrongScope));

        let mut wrong_nonce = resp.clone();
        wrong_nonce.nonce[0] ^= 0x01;
        prop_assert_eq!(prober.receive(&wrong_nonce, respond_at), Err(ProbeError::WrongNonce));

        let mut wrong_digest = resp.clone();
        wrong_digest.request_digest[0] ^= 0x01;
        prop_assert_eq!(prober.receive(&wrong_digest, respond_at), Err(ProbeError::WrongRequest));

        prop_assert_eq!(prober.receive(&resp, req.expires_at), Err(ProbeError::Late));
        prop_assert_eq!(prober.receive(&resp, t0), Err(ProbeError::BadTime));

        let mut bad_sig = resp.clone();
        bad_sig.signature[0] ^= 0xff;
        prop_assert_eq!(prober.receive(&bad_sig, respond_at), Err(ProbeError::BadSignature));

        // Still in flight after all refusals.
        prop_assert!(prober.in_flight("peer-b"));
        prop_assert_eq!(prober.fresh_evidence_count(respond_at), 0);

        // Valid receive clears in-flight and records Reachable evidence.
        prop_assert_eq!(prober.receive(&resp, respond_at), Ok(()));
        prop_assert!(!prober.in_flight("peer-b"));
        prop_assert_eq!(prober.in_flight_count(), 0);
        prop_assert_eq!(prober.fresh_evidence_count(respond_at), 1);

        let Some(ev) = prober.evidence("peer-b", respond_at) else {
            return Err(TestCaseError::fail("expected fresh Reachable evidence"));
        };
        prop_assert_eq!(ev.status, LinkStatus::Reachable);
        prop_assert_eq!(ev.observed_at, respond_at);
        prop_assert_eq!(ev.expires_at, respond_at.saturating_add(ttl));

        let Some(obs) = prober.observation(respond_at) else {
            return Err(TestCaseError::fail("expected RouteObservation from fresh evidence"));
        };
        prop_assert_eq!(obs.observer, "node-a");
        prop_assert_eq!(obs.scope, "scope-1");
        prop_assert_eq!(obs.expires_at, ev.expires_at);
        prop_assert_eq!(obs.links.get("peer-b"), Some(&LinkStatus::Reachable));

        // Rollback via disable() drops all evidence and blocks start().
        prober.disable();
        prop_assert!(!prober.is_enabled());
        prop_assert_eq!(prober.fresh_evidence_count(respond_at), 0);
        prop_assert!(prober.due(respond_at).is_empty());
        prop_assert_eq!(prober.start("peer-b", nonce, respond_at).err(), Some(ProbeError::Disabled));

        // Re-enabling makes peer due again, and timeout records Unreachable.
        let t_resume = respond_at.saturating_add(10);
        prober.enable(t_resume);
        prop_assert!(prober.is_enabled());
        prop_assert_eq!(prober.due(t_resume), vec!["peer-b".to_owned()]);
        let Ok(req2) = prober.start("peer-b", nonce, t_resume) else {
            return Err(TestCaseError::fail("Prober::start after enable failed"));
        };
        let expired_peers = prober.expire(req2.expires_at);
        prop_assert_eq!(expired_peers, vec!["peer-b".to_owned()]);
        prop_assert_eq!(prober.in_flight_count(), 0);
        let Some(ev2) = prober.evidence("peer-b", req2.expires_at) else {
            return Err(TestCaseError::fail("expected Unreachable evidence after expire"));
        };
        prop_assert_eq!(ev2.status, LinkStatus::Unreachable);
        prop_assert_eq!(ev2.observed_at, req2.expires_at);
    }
}

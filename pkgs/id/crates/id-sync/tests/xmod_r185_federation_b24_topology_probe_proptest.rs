//! Property-based tests for `id_sync::federation::slices::b24_topology_probe`
//! signed probe request/response verification, `Prober` lifecycle, refusal
//! precedence, disable/enable controls, and TTL/timeout expiry invariants.
//!
//! Producer batch: `gemini-id-sync-audit-r185` (`Refs #10265, #9110`).

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b24_topology_probe::{
    ConfigError, Nonce, ProbeConfig, ProbeError, Prober, RespondError, respond,
};
use proptest::prelude::*;

fn make_config(interval: u64, jitter: u64, timeout: u64, ttl: u64) -> ProbeConfig {
    ProbeConfig {
        interval,
        jitter,
        timeout,
        ttl,
    }
}

proptest! {
    #[test]
    fn prober_new_rejects_self_probe_and_zero_durations(
        secret in any::<[u8; 32]>(),
        me in "[a-z]{1,8}",
        interval in 0u64..1000u64,
        jitter in 0u64..1000u64,
        now in 0u64..1_000_000u64,
    ) {
        let key = SigningKey::from_bytes(&secret);
        let mut self_peers = BTreeMap::new();
        self_peers.insert(me.clone(), key.verifying_key());

        let err_self = Prober::new(
            me.clone(),
            key.clone(),
            "scope-a".to_owned(),
            make_config(interval, jitter, 10, 20),
            self_peers,
            now,
        );
        prop_assert_eq!(err_self.err(), Some(ConfigError::SelfProbe));

        let err_timeout = Prober::new(
            me.clone(),
            key.clone(),
            "scope-a".to_owned(),
            make_config(interval, jitter, 0, 20),
            BTreeMap::new(),
            now,
        );
        prop_assert_eq!(err_timeout.err(), Some(ConfigError::ZeroDuration));

        let err_ttl = Prober::new(
            me,
            key,
            "scope-a".to_owned(),
            make_config(interval, jitter, 10, 0),
            BTreeMap::new(),
            now,
        );
        prop_assert_eq!(err_ttl.err(), Some(ConfigError::ZeroDuration));
    }

    #[test]
    fn probe_start_respond_receive_roundtrip_and_evidence_ttl(
        prober_secret in any::<[u8; 32]>(),
        peer_secret in any::<[u8; 32]>(),
        nonce in any::<Nonce>(),
        now in 0u64..1_000_000u64,
        timeout in 2u64..=1000u64,
        ttl in 1u64..=1000u64,
        jitter in 0u64..=500u64,
    ) {
        let prober_key = SigningKey::from_bytes(&prober_secret);
        let peer_key = SigningKey::from_bytes(&peer_secret);
        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), peer_key.verifying_key());

        let Ok(mut prober) = Prober::new(
            "peer-a".to_owned(),
            prober_key.clone(),
            "scope-1".to_owned(),
            make_config(60, jitter, timeout, ttl),
            peers,
            now,
        ) else {
            return Err(TestCaseError::fail("valid prober config failed"));
        };
        prop_assert!(prober.is_enabled());
        prop_assert_eq!(prober.peer_count(), 1);
        prop_assert_eq!(prober.due(now), vec!["peer-b".to_owned()]);

        let Ok(req) = prober.start("peer-b", nonce, now) else {
            return Err(TestCaseError::fail("start failed for configured peer"));
        };
        prop_assert!(prober.in_flight("peer-b"));
        prop_assert_eq!(prober.in_flight_count(), 1);
        prop_assert_eq!(prober.start("peer-b", nonce, now), Err(ProbeError::InFlight));
        prop_assert_eq!(prober.start("unknown", nonce, now), Err(ProbeError::UnknownPeer));

        let resp_time = now + 1;
        let Ok(resp) = respond(&peer_key, "peer-b", &req, &prober_key.verifying_key(), resp_time)
        else {
            return Err(TestCaseError::fail("valid probe response failed"));
        };
        prop_assert_eq!(resp.request_digest, req.digest());

        prop_assert_eq!(prober.receive(&resp, resp_time), Ok(()));
        prop_assert!(!prober.in_flight("peer-b"));
        prop_assert_eq!(prober.in_flight_count(), 0);
        prop_assert_eq!(prober.fresh_evidence_count(resp_time), 1);

        let Some(ev) = prober.evidence("peer-b", resp_time) else {
            return Err(TestCaseError::fail("fresh evidence missing after receive"));
        };
        prop_assert!(ev.is_fresh(resp_time));
        prop_assert_eq!(ev.remaining_ttl(resp_time), ttl);
        prop_assert_eq!(prober.evidence("peer-b", resp_time + ttl), None);
        prop_assert_eq!(prober.fresh_evidence_count(resp_time + ttl), 0);
    }

    #[test]
    fn respond_and_receive_reject_tampering_and_bad_timing(
        prober_secret in any::<[u8; 32]>(),
        peer_secret in any::<[u8; 32]>(),
        other_secret in any::<[u8; 32]>(),
        nonce in any::<Nonce>(),
        now in 10u64..1_000_000u64,
        flip_mask in 1u8..=u8::MAX,
    ) {
        let prober_key = SigningKey::from_bytes(&prober_secret);
        let peer_key = SigningKey::from_bytes(&peer_secret);
        let other_key = SigningKey::from_bytes(&other_secret);
        prop_assume!(prober_key.verifying_key() != other_key.verifying_key());

        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), peer_key.verifying_key());

        let Ok(mut prober) = Prober::new(
            "peer-a".to_owned(),
            prober_key.clone(),
            "scope-1".to_owned(),
            make_config(60, 10, 20, 60),
            peers,
            now,
        ) else {
            return Err(TestCaseError::fail("valid prober config failed"));
        };
        let Ok(req) = prober.start("peer-b", nonce, now) else {
            return Err(TestCaseError::fail("start failed"));
        };

        // Responder checks
        prop_assert_eq!(
            respond(&peer_key, "peer-other", &req, &prober_key.verifying_key(), now),
            Err(RespondError::NotForMe)
        );
        prop_assert_eq!(
            respond(&peer_key, "peer-b", &req, &other_key.verifying_key(), now),
            Err(RespondError::BadSignature)
        );
        prop_assert_eq!(
            respond(&peer_key, "peer-b", &req, &prober_key.verifying_key(), req.expires_at),
            Err(RespondError::Expired)
        );

        let Ok(resp) = respond(&peer_key, "peer-b", &req, &prober_key.verifying_key(), now + 1)
        else {
            return Err(TestCaseError::fail("valid respond failed"));
        };

        // Prober receive checks (none clear in-flight)
        let mut wrong_prober = resp.clone();
        wrong_prober.prober = "peer-x".to_owned();
        prop_assert_eq!(prober.receive(&wrong_prober, now + 1), Err(ProbeError::WrongProber));

        let mut wrong_scope = resp.clone();
        wrong_scope.scope = "scope-other".to_owned();
        prop_assert_eq!(prober.receive(&wrong_scope, now + 1), Err(ProbeError::WrongScope));

        let mut wrong_nonce = resp.clone();
        wrong_nonce.nonce[0] ^= flip_mask;
        prop_assert_eq!(prober.receive(&wrong_nonce, now + 1), Err(ProbeError::WrongNonce));

        let mut wrong_req = resp.clone();
        wrong_req.request_digest[0] ^= flip_mask;
        prop_assert_eq!(prober.receive(&wrong_req, now + 1), Err(ProbeError::WrongRequest));

        prop_assert_eq!(prober.receive(&resp, req.expires_at), Err(ProbeError::Late));
        prop_assert_eq!(prober.receive(&resp, now), Err(ProbeError::BadTime));

        let mut bad_sig = resp;
        bad_sig.signature[0] ^= flip_mask;
        prop_assert_eq!(prober.receive(&bad_sig, now + 1), Err(ProbeError::BadSignature));

        prop_assert!(prober.in_flight("peer-b"));
    }

    #[test]
    fn prober_disable_enable_and_expire_lifecycle(
        prober_secret in any::<[u8; 32]>(),
        peer_secret in any::<[u8; 32]>(),
        nonce in any::<Nonce>(),
        now in 0u64..1_000_000u64,
        timeout in 2u64..=500u64,
    ) {
        let prober_key = SigningKey::from_bytes(&prober_secret);
        let peer_key = SigningKey::from_bytes(&peer_secret);
        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), peer_key.verifying_key());

        let Ok(mut prober) = Prober::new(
            "peer-a".to_owned(),
            prober_key,
            "scope-1".to_owned(),
            make_config(60, 0, timeout, 60),
            peers,
            now,
        ) else {
            return Err(TestCaseError::fail("valid prober config failed"));
        };

        prober.disable();
        prop_assert!(!prober.is_enabled());
        prop_assert!(prober.due(now).is_empty());
        prop_assert_eq!(prober.start("peer-b", nonce, now), Err(ProbeError::Disabled));

        prober.enable(now);
        prop_assert!(prober.is_enabled());
        let Ok(req) = prober.start("peer-b", nonce, now) else {
            return Err(TestCaseError::fail("start after enable failed"));
        };

        prop_assert!(prober.expire(req.expires_at - 1).is_empty());
        prop_assert!(prober.in_flight("peer-b"));

        prop_assert_eq!(prober.expire(req.expires_at), vec!["peer-b".to_owned()]);
        prop_assert!(!prober.in_flight("peer-b"));
    }
}

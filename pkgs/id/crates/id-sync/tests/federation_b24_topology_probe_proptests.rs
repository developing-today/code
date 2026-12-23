//! Property-based tests for federation B24 nonce-bound topology probes.
//!
//! Covers configuration validation, request/response signing and nonce/scope/peer
//! binding, timeout expiration to Unreachable evidence, disable/enable lifecycle,
//! and local RouteObservation synthesis.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "../src/federation/slices/b32_ingest_gate.rs"]
#[allow(dead_code)]
mod b32_ingest_gate;

#[path = "../src/federation/slices/b23_routing_state.rs"]
#[allow(dead_code)]
mod b23_routing_state;

#[path = "../src/federation/slices/b24_topology_probe.rs"]
#[allow(dead_code)]
mod b24_topology_probe;

use std::collections::BTreeMap;

use b23_routing_state::LinkStatus;
use b24_topology_probe::{
    ConfigError, Nonce, ProbeConfig, ProbeError, Prober, REQUEST_DOMAIN, RESPONSE_DOMAIN,
    RespondError, respond,
};
use ed25519_dalek::{SigningKey, VerifyingKey};
use proptest::prelude::*;

const SCOPE: &str = "routing/public";

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn vk(seed: u8) -> VerifyingKey {
    key(seed).verifying_key()
}

fn default_peers() -> BTreeMap<String, VerifyingKey> {
    BTreeMap::from([
        ("bob".to_owned(), vk(2)),
        ("carol".to_owned(), vk(3)),
    ])
}

fn default_config(interval: u64, jitter: u64, timeout: u64, ttl: u64) -> ProbeConfig {
    ProbeConfig {
        interval,
        jitter,
        timeout,
        ttl,
    }
}

proptest! {
    #[test]
    fn prop_config_rejects_self_probe_and_zero_durations(
        interval in 1u64..100,
        jitter in 0u64..20,
        timeout in 1u64..50,
        ttl in 1u64..200,
        now in 10u64..1_000,
    ) {
        let mut self_peers = default_peers();
        self_peers.insert("alice".to_owned(), vk(1));
        let err_self = Prober::new(
            "alice".to_owned(),
            key(1),
            SCOPE.to_owned(),
            default_config(interval, jitter, timeout, ttl),
            self_peers,
            now,
        );
        prop_assert_eq!(err_self.err(), Some(ConfigError::SelfProbe));

        let err_zero_timeout = Prober::new(
            "alice".to_owned(),
            key(1),
            SCOPE.to_owned(),
            default_config(interval, jitter, 0, ttl),
            default_peers(),
            now,
        );
        prop_assert_eq!(err_zero_timeout.err(), Some(ConfigError::ZeroDuration));

        let err_zero_ttl = Prober::new(
            "alice".to_owned(),
            key(1),
            SCOPE.to_owned(),
            default_config(interval, jitter, timeout, 0),
            default_peers(),
            now,
        );
        prop_assert_eq!(err_zero_ttl.err(), Some(ConfigError::ZeroDuration));
    }

    #[test]
    fn prop_honest_probe_roundtrip_updates_reachable_evidence_and_observation(
        nonce in any::<Nonce>(),
        now in 100u64..5_000,
        rtt in 0u64..5,
        ttl in 10u64..200,
    ) {
        let cfg = default_config(20, 3, 5, ttl);
        let mut prober = Prober::new(
            "alice".to_owned(),
            key(1),
            SCOPE.to_owned(),
            cfg,
            default_peers(),
            now,
        )
        .unwrap();

        prop_assert!(prober.due(now).contains(&"bob".to_owned()));
        let req = prober.start("bob", nonce, now).unwrap();
        prop_assert!(prober.in_flight("bob"));
        prop_assert!(req.preimage().starts_with(REQUEST_DOMAIN));
        prop_assert_eq!(prober.start("bob", nonce, now).err(), Some(ProbeError::InFlight));

        let resp_time = now + rtt;
        let resp = respond(&key(2), "bob", &req, &vk(1), resp_time).unwrap();
        prop_assert!(resp.preimage().starts_with(RESPONSE_DOMAIN));
        prop_assert_eq!(resp.request_digest, req.digest());

        prop_assert_eq!(prober.receive(&resp, resp_time), Ok(()));
        prop_assert!(!prober.in_flight("bob"));

        let ev = prober.evidence("bob", resp_time).expect("fresh evidence expected");
        prop_assert_eq!(ev.status, LinkStatus::Reachable);
        prop_assert_eq!(ev.observed_at, resp_time);
        prop_assert_eq!(ev.expires_at, resp_time + ttl);

        let obs = prober.observation(resp_time).expect("observation expected");
        prop_assert_eq!(obs.observer, "alice");
        prop_assert_eq!(obs.scope, SCOPE);
        prop_assert_eq!(obs.links.get("bob"), Some(&LinkStatus::Reachable));
        prop_assert!(prober.evidence("bob", resp_time + ttl).is_none());
    }

    #[test]
    fn prop_tampered_responses_and_wrong_responder_are_rejected(
        nonce in any::<Nonce>(),
        now in 100u64..5_000,
        flip in 1u8..=255,
    ) {
        let cfg = default_config(20, 0, 10, 50);
        let mut prober = Prober::new(
            "alice".to_owned(),
            key(1),
            SCOPE.to_owned(),
            cfg,
            default_peers(),
            now,
        )
        .unwrap();

        let req = prober.start("bob", nonce, now).unwrap();

        // Wrong responder cannot answer a probe targeted at bob.
        prop_assert_eq!(
            respond(&key(3), "carol", &req, &vk(1), now + 1).err(),
            Some(RespondError::NotForMe)
        );
        // Expired request cannot be answered.
        prop_assert_eq!(
            respond(&key(2), "bob", &req, &vk(1), now + 11).err(),
            Some(RespondError::Expired)
        );

        let valid_resp = respond(&key(2), "bob", &req, &vk(1), now + 2).unwrap();

        // Tampered nonce -> WrongNonce.
        let mut bad_nonce = valid_resp.clone();
        bad_nonce.nonce[0] ^= flip;
        prop_assert_eq!(prober.receive(&bad_nonce, now + 2), Err(ProbeError::WrongNonce));

        // Tampered request digest -> WrongRequest.
        let mut bad_digest = valid_resp.clone();
        bad_digest.request_digest[0] ^= flip;
        prop_assert_eq!(prober.receive(&bad_digest, now + 2), Err(ProbeError::WrongRequest));

        // Tampered signature -> BadSignature.
        let mut bad_sig = valid_resp.clone();
        bad_sig.signature[0] ^= flip;
        prop_assert_eq!(prober.receive(&bad_sig, now + 2), Err(ProbeError::BadSignature));

        // Late arrival after timeout -> Late.
        prop_assert_eq!(prober.receive(&valid_resp, now + 11), Err(ProbeError::Late));

        // In-flight probe must still be open until expired or legitimately answered.
        prop_assert!(prober.in_flight("bob"));
    }

    #[test]
    fn prop_timeout_expiration_marks_unreachable_and_disable_blocks_probing(
        nonce in any::<Nonce>(),
        now in 100u64..5_000,
        timeout in 1u64..20,
        ttl in 10u64..100,
    ) {
        let cfg = default_config(20, 0, timeout, ttl);
        let mut prober = Prober::new(
            "alice".to_owned(),
            key(1),
            SCOPE.to_owned(),
            cfg,
            default_peers(),
            now,
        )
        .unwrap();

        let _req = prober.start("bob", nonce, now).unwrap();
        let expired = prober.expire(now + timeout + 1);
        prop_assert_eq!(expired, vec!["bob".to_owned()]);
        prop_assert!(!prober.in_flight("bob"));

        let ev = prober.evidence("bob", now + timeout + 1).expect("unreachable evidence expected");
        prop_assert_eq!(ev.status, LinkStatus::Unreachable);

        prober.disable();
        prop_assert!(prober.due(now + timeout + 100).is_empty());
        prop_assert_eq!(
            prober.start("carol", nonce, now + timeout + 100).err(),
            Some(ProbeError::Disabled)
        );
        prober.enable(now + timeout + 100);
        prop_assert!(!prober.due(now + timeout + 100).is_empty());
    }
}

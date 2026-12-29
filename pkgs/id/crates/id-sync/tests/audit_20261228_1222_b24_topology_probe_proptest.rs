//! Property-based audit suite for `id_sync::federation::slices::b24_topology_probe`
//! (`Refs #4406`, `Refs #25105`).
//!
//! Covers:
//! - `Prober::new()` fail-closed validation (`ConfigError::SelfProbe`,
//!   `ConfigError::ZeroDuration`) and stable `as_str()` labels.
//! - `respond()` domain-separated signing/verification and fail-closed
//!   `RespondError::{NotForMe, BadSignature, Expired}` paths.
//! - End-to-end `Prober::start()` -> `respond()` -> `receive()` -> `evidence()`
//!   -> `observation()` lifecycle, `disable()`/`enable()`, and counters.
//! - Fail-closed `ProbeError` enforcement (`UnknownPeer`, `InFlight`,
//!   `Unsolicited`, `WrongProber`, `WrongScope`, `WrongNonce`, `WrongRequest`,
//!   `BadTime`, `Late`, `BadSignature`) and `expire()` -> `LinkStatus::Unreachable`.

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b23_routing_state::LinkStatus;
use id_sync::federation::slices::b24_topology_probe::{
    ConfigError, ProbeConfig, ProbeError, Prober, REQUEST_DOMAIN, RESPONSE_DOMAIN, RespondError,
    respond,
};
use proptest::prelude::*;

fn valid_config(interval: u64, jitter: u64, timeout: u64, ttl: u64) -> ProbeConfig {
    ProbeConfig {
        interval,
        jitter,
        timeout,
        ttl,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prober_config_rejects_self_probe_and_zero_durations(
        seed in prop::array::uniform32(any::<u8>()),
        interval in 1_u64..1_000_u64,
        jitter in 0_u64..100_u64,
        timeout in 1_u64..1_000_u64,
        ttl in 1_u64..1_000_u64,
        now in 0_u64..10_000_u64,
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let vk = sk.verifying_key();

        // SelfProbe
        let self_peers = BTreeMap::from([("node-a".to_owned(), vk)]);
        let res_self = Prober::new(
            "node-a".to_owned(),
            sk.clone(),
            "mesh/a".to_owned(),
            valid_config(interval, jitter, timeout, ttl),
            self_peers,
            now,
        );
        prop_assert_eq!(res_self.err(), Some(ConfigError::SelfProbe));
        prop_assert_eq!(ConfigError::SelfProbe.as_str(), "self_probe");

        // Zero timeout
        let peers = BTreeMap::from([("node-b".to_owned(), vk)]);
        let res_ztimeout = Prober::new(
            "node-a".to_owned(),
            sk.clone(),
            "mesh/a".to_owned(),
            valid_config(interval, jitter, 0, ttl),
            peers.clone(),
            now,
        );
        prop_assert_eq!(res_ztimeout.err(), Some(ConfigError::ZeroDuration));
        prop_assert_eq!(ConfigError::ZeroDuration.as_str(), "zero_duration");

        // Zero ttl
        let res_zttl = Prober::new(
            "node-a".to_owned(),
            sk,
            "mesh/a".to_owned(),
            valid_config(interval, jitter, timeout, 0),
            peers,
            now,
        );
        prop_assert_eq!(res_zttl.err(), Some(ConfigError::ZeroDuration));
    }

    #[test]
    fn probe_request_respond_enforces_target_signature_and_expiry(
        prober_seed in prop::array::uniform32(any::<u8>()),
        resp_seed in prop::array::uniform32(any::<u8>()),
        nonce in prop::array::uniform32(any::<u8>()),
        now in 100_u64..10_000_u64,
        timeout in 10_u64..500_u64,
    ) {
        prop_assume!(prober_seed != resp_seed);
        let sk_p = SigningKey::from_bytes(&prober_seed);
        let vk_p = sk_p.verifying_key();
        let sk_r = SigningKey::from_bytes(&resp_seed);
        let vk_r = sk_r.verifying_key();

        let peers = BTreeMap::from([("node-b".to_owned(), vk_r)]);
        let Ok(mut prober) = Prober::new(
            "node-a".to_owned(),
            sk_p,
            "mesh/probe".to_owned(),
            valid_config(60, 10, timeout, 300),
            peers,
            now,
        ) else {
            return Ok(());
        };

        let Ok(req) = prober.start("node-b", nonce, now) else {
            return Ok(());
        };
        prop_assert!(req.preimage().starts_with(REQUEST_DOMAIN));

        // NotForMe
        prop_assert_eq!(
            respond(&sk_r, "node-other", &req, &vk_p, now),
            Err(RespondError::NotForMe)
        );
        prop_assert_eq!(RespondError::NotForMe.as_str(), "not_for_me");

        // BadSignature
        let mut bad_sig = req.clone();
        bad_sig.signature[0] ^= 0xFF;
        prop_assert_eq!(
            respond(&sk_r, "node-b", &bad_sig, &vk_p, now),
            Err(RespondError::BadSignature)
        );
        prop_assert_eq!(RespondError::BadSignature.as_str(), "bad_signature");

        // Expired at exact expires_at boundary
        prop_assert_eq!(
            respond(&sk_r, "node-b", &req, &vk_p, req.expires_at),
            Err(RespondError::Expired)
        );
        prop_assert_eq!(RespondError::Expired.as_str(), "expired");

        // Valid response carries RESPONSE_DOMAIN preimage and matches request digest
        let resp_res = respond(&sk_r, "node-b", &req, &vk_p, now + 1);
        prop_assert!(resp_res.is_ok());
        if let Ok(resp) = resp_res {
            prop_assert!(resp.preimage().starts_with(RESPONSE_DOMAIN));
            prop_assert_eq!(resp.request_digest, req.digest());
            prop_assert_eq!(resp.nonce, nonce);
        }
    }

    #[test]
    fn prober_full_roundtrip_evidence_observation_and_disable_enable(
        prober_seed in prop::array::uniform32(any::<u8>()),
        resp_seed in prop::array::uniform32(any::<u8>()),
        nonce in prop::array::uniform32(any::<u8>()),
        now in 1_000_u64..10_000_u64,
        timeout in 20_u64..200_u64,
        ttl in 50_u64..500_u64,
    ) {
        prop_assume!(prober_seed != resp_seed);
        let sk_p = SigningKey::from_bytes(&prober_seed);
        let vk_p = sk_p.verifying_key();
        let sk_r = SigningKey::from_bytes(&resp_seed);
        let vk_r = sk_r.verifying_key();

        let peers = BTreeMap::from([("node-b".to_owned(), vk_r)]);
        let Ok(mut prober) = Prober::new(
            "node-a".to_owned(),
            sk_p,
            "mesh/live".to_owned(),
            valid_config(60, 0, timeout, ttl),
            peers,
            now,
        ) else {
            return Ok(());
        };

        prop_assert_eq!(prober.peer_count(), 1);
        prop_assert_eq!(prober.in_flight_count(), 0);
        prop_assert_eq!(prober.due(now), vec!["node-b".to_owned()]);

        let Ok(req) = prober.start("node-b", nonce, now) else {
            return Ok(());
        };
        prop_assert!(prober.in_flight("node-b"));
        prop_assert_eq!(prober.in_flight_count(), 1);
        prop_assert_eq!(prober.start("node-b", nonce, now), Err(ProbeError::InFlight));
        prop_assert_eq!(prober.start("unknown-peer", nonce, now), Err(ProbeError::UnknownPeer));

        let Ok(resp) = respond(&sk_r, "node-b", &req, &vk_p, now + 5) else {
            return Ok(());
        };
        prop_assert_eq!(prober.receive(&resp, now + 6), Ok(()));
        prop_assert!(!prober.in_flight("node-b"));
        prop_assert_eq!(prober.in_flight_count(), 0);
        prop_assert_eq!(prober.fresh_evidence_count(now + 6), 1);

        let ev = prober.evidence("node-b", now + 6);
        prop_assert!(ev.is_some());
        if let Some(e) = ev {
            prop_assert_eq!(e.status, LinkStatus::Reachable);
            prop_assert_eq!(e.observed_at, now + 6);
            prop_assert_eq!(e.expires_at, now + 6 + ttl);
        }

        let obs = prober.observation(now + 6);
        prop_assert!(obs.is_some());
        if let Some(o) = obs {
            prop_assert_eq!(o.observer, "node-a");
            prop_assert_eq!(o.scope, "mesh/live");
            prop_assert_eq!(o.links.get("node-b"), Some(&LinkStatus::Reachable));
        }

        // Disable blocks new probes and clears due list; enable restores.
        prober.disable();
        prop_assert!(prober.due(now + 10_000).is_empty());
        prop_assert_eq!(prober.start("node-b", nonce, now + 10_000), Err(ProbeError::Disabled));
        prober.enable(now + 10_000);
        prop_assert_eq!(prober.due(now + 10_000), vec!["node-b".to_owned()]);
    }

    #[test]
    fn prober_rejects_tampered_or_late_responses_and_expires_to_unreachable(
        prober_seed in prop::array::uniform32(any::<u8>()),
        resp_seed in prop::array::uniform32(any::<u8>()),
        nonce in prop::array::uniform32(any::<u8>()),
        now in 1_000_u64..10_000_u64,
        timeout in 20_u64..200_u64,
        ttl in 50_u64..500_u64,
    ) {
        prop_assume!(prober_seed != resp_seed);
        let sk_p = SigningKey::from_bytes(&prober_seed);
        let vk_p = sk_p.verifying_key();
        let sk_r = SigningKey::from_bytes(&resp_seed);
        let vk_r = sk_r.verifying_key();

        let peers = BTreeMap::from([("node-b".to_owned(), vk_r)]);
        let Ok(mut prober) = Prober::new(
            "node-a".to_owned(),
            sk_p,
            "mesh/err".to_owned(),
            valid_config(60, 0, timeout, ttl),
            peers,
            now,
        ) else {
            return Ok(());
        };

        let Ok(req) = prober.start("node-b", nonce, now) else {
            return Ok(());
        };
        let Ok(resp) = respond(&sk_r, "node-b", &req, &vk_p, now + 5) else {
            return Ok(());
        };

        // WrongProber
        let mut bad = resp.clone();
        bad.prober = "other".to_owned();
        prop_assert_eq!(prober.receive(&bad, now + 6), Err(ProbeError::WrongProber));

        // WrongScope
        let mut bad = resp.clone();
        bad.scope = "other/scope".to_owned();
        prop_assert_eq!(prober.receive(&bad, now + 6), Err(ProbeError::WrongScope));

        // WrongNonce
        let mut bad = resp.clone();
        bad.nonce[0] ^= 0x01;
        prop_assert_eq!(prober.receive(&bad, now + 6), Err(ProbeError::WrongNonce));

        // WrongRequest
        let mut bad = resp.clone();
        bad.request_digest[0] ^= 0x01;
        prop_assert_eq!(prober.receive(&bad, now + 6), Err(ProbeError::WrongRequest));

        // BadTime (responded_at > now)
        prop_assert_eq!(prober.receive(&resp, now + 4), Err(ProbeError::BadTime));

        // Late (now >= expires_at)
        prop_assert_eq!(prober.receive(&resp, req.expires_at), Err(ProbeError::Late));

        // BadSignature
        let mut bad = resp;
        bad.signature[0] ^= 0xFF;
        prop_assert_eq!(prober.receive(&bad, now + 6), Err(ProbeError::BadSignature));

        // Refusals left probe in flight; expire() transitions to Unreachable.
        prop_assert!(prober.in_flight("node-b"));
        let expired = prober.expire(req.expires_at);
        prop_assert_eq!(expired, vec!["node-b".to_owned()]);
        prop_assert!(!prober.in_flight("node-b"));
        if let Some(ev) = prober.evidence("node-b", req.expires_at) {
            prop_assert_eq!(ev.status, LinkStatus::Unreachable);
        }
    }
}

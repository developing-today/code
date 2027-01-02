//! Property-based audit suite for `id_sync::federation::slices::b24_topology_probe`
//! (Run 226, `gemini-id-sync-audit-r226`, Refs #10265).
//!
//! Covers:
//! - `Prober::new` config validation (`SelfProbe` precedence over `ZeroDuration`),
//!   `ProbeRequest`/`ProbeResponse` preimage domain separation and tamper sensitivity,
//!   and pairwise-distinct `as_str()` labels for `ConfigError`, `RespondError`, `ProbeError`.
//! - `respond` refusal precedence (`NotForMe` > `BadSignature` > `Expired`) and honest
//!   `start` -> `respond` -> `receive` lifecycle recording `LinkStatus::Reachable`
//!   with `Evidence::is_fresh` and `remaining_ttl`.
//! - `Prober::receive` fail-closed refusal checks (`Unsolicited`, `WrongProber`,
//!   `WrongScope`, `WrongNonce`, `WrongRequest`, `Late`, `BadTime`, `BadSignature`)
//!   leaving in-flight and evidence state strictly unchanged on refusal.
//! - `Prober::expire` timeout-to-`Unreachable`, `Prober::observation` partial view and
//!   minimum-`expires_at`, and `Prober::disable`/`enable` rollback/reschedule invariants.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b23_routing_state::LinkStatus;
use id_sync::federation::slices::b24_topology_probe::{
    ConfigError, ProbeConfig, ProbeError, Prober, REQUEST_DOMAIN, RESPONSE_DOMAIN, RespondError,
    respond,
};
use proptest::prelude::*;

fn signing_key(seed: [u8; 32]) -> SigningKey {
    SigningKey::from_bytes(&seed)
}

fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn arb_config() -> impl Strategy<Value = ProbeConfig> {
    (
        1_u64..=1_000_u64,
        0_u64..=500_u64,
        1_u64..=500_u64,
        1_u64..=2_000_u64,
    )
        .prop_map(|(interval, jitter, timeout, ttl)| ProbeConfig {
            interval,
            jitter,
            timeout,
            ttl,
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `Prober::new` enforces `SelfProbe` ahead of `ZeroDuration`, rejects zero
    /// timeout or zero TTL, and all error `as_str()` labels are pairwise distinct.
    #[test]
    fn prober_config_validation_and_error_label_uniqueness(
        prober_seed in arb_bytes32(),
        peer_seed in arb_bytes32(),
        interval in 0_u64..=1_000_u64,
        jitter in 0_u64..=500_u64,
        positive in 1_u64..=500_u64,
        now in 0_u64..=10_000_u64,
    ) {
        let prober_key = signing_key(prober_seed);
        let peer_key = signing_key(peer_seed);

        // SelfProbe wins even when timeout and ttl are 0.
        let mut self_peers = BTreeMap::new();
        self_peers.insert("node-a".to_owned(), prober_key.verifying_key());
        let zero_cfg = ProbeConfig {
            interval,
            jitter,
            timeout: 0,
            ttl: 0,
        };
        prop_assert_eq!(
            Prober::new(
                "node-a".to_owned(),
                prober_key.clone(),
                "scope-1".to_owned(),
                zero_cfg,
                self_peers,
                now,
            )
            .err(),
            Some(ConfigError::SelfProbe)
        );

        // Zero timeout -> ZeroDuration
        let mut peers = BTreeMap::new();
        peers.insert("node-b".to_owned(), peer_key.verifying_key());
        prop_assert_eq!(
            Prober::new(
                "node-a".to_owned(),
                prober_key.clone(),
                "scope-1".to_owned(),
                ProbeConfig {
                    interval,
                    jitter,
                    timeout: 0,
                    ttl: positive,
                },
                peers.clone(),
                now,
            )
            .err(),
            Some(ConfigError::ZeroDuration)
        );

        // Zero TTL -> ZeroDuration
        prop_assert_eq!(
            Prober::new(
                "node-a".to_owned(),
                prober_key,
                "scope-1".to_owned(),
                ProbeConfig {
                    interval,
                    jitter,
                    timeout: positive,
                    ttl: 0,
                },
                peers,
                now,
            )
            .err(),
            Some(ConfigError::ZeroDuration)
        );

        // Error labels are pairwise distinct.
        let cfg_labels: BTreeSet<&str> = [ConfigError::SelfProbe.as_str(), ConfigError::ZeroDuration.as_str()]
            .into_iter()
            .collect();
        prop_assert_eq!(cfg_labels.len(), 2);

        let resp_labels: BTreeSet<&str> = [
            RespondError::NotForMe.as_str(),
            RespondError::BadSignature.as_str(),
            RespondError::Expired.as_str(),
        ]
        .into_iter()
        .collect();
        prop_assert_eq!(resp_labels.len(), 3);

        let probe_labels: BTreeSet<&str> = [
            ProbeError::Disabled.as_str(),
            ProbeError::UnknownPeer.as_str(),
            ProbeError::InFlight.as_str(),
            ProbeError::Unsolicited.as_str(),
            ProbeError::WrongProber.as_str(),
            ProbeError::WrongScope.as_str(),
            ProbeError::WrongNonce.as_str(),
            ProbeError::WrongRequest.as_str(),
            ProbeError::BadTime.as_str(),
            ProbeError::Late.as_str(),
            ProbeError::BadSignature.as_str(),
        ]
        .into_iter()
        .collect();
        prop_assert_eq!(probe_labels.len(), 11);
    }

    /// `respond` enforces `NotForMe` > `BadSignature` > `Expired`, and a valid
    /// `start` -> `respond` -> `receive` round-trip binds preimages/digests and
    /// records fresh `Reachable` evidence while rejecting duplicate `InFlight` starts.
    #[test]
    fn respond_precedence_and_honest_probe_round_trip(
        prober_seed in arb_bytes32(),
        peer_seed in arb_bytes32(),
        nonce in arb_bytes32(),
        cfg in arb_config(),
        now in 100_u64..=100_000_u64,
        byte_delta in 1_u8..=255_u8,
    ) {
        let prober_key = signing_key(prober_seed);
        let peer_key = signing_key(peer_seed);
        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), peer_key.verifying_key());

        let mut prober = match Prober::new(
            "peer-a".to_owned(),
            prober_key.clone(),
            "scope-main".to_owned(),
            cfg,
            peers,
            now,
        ) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("Prober::new failed: {err:?}"))),
        };
        prop_assert!(prober.is_enabled());
        prop_assert_eq!(prober.peer_count(), 1);
        prop_assert_eq!(prober.due(now), vec!["peer-b".to_owned()]);
        prop_assert_eq!(prober.start("unknown-peer", nonce, now), Err(ProbeError::UnknownPeer));

        let req = match prober.start("peer-b", nonce, now) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("start failed: {err:?}"))),
        };
        prop_assert!(req.preimage().starts_with(REQUEST_DOMAIN));
        prop_assert!(prober.in_flight("peer-b"));
        prop_assert_eq!(prober.in_flight_count(), 1);
        prop_assert!(prober.due(now).is_empty());
        prop_assert_eq!(prober.start("peer-b", nonce, now), Err(ProbeError::InFlight));

        // 1. NotForMe precedes BadSignature and Expired.
        let mut bad_sig_req = req.clone();
        bad_sig_req.signature[0] ^= byte_delta;
        prop_assert_eq!(
            respond(&peer_key, "peer-c", &bad_sig_req, &prober_key.verifying_key(), req.expires_at),
            Err(RespondError::NotForMe)
        );
        // 2. BadSignature precedes Expired.
        prop_assert_eq!(
            respond(&peer_key, "peer-b", &bad_sig_req, &prober_key.verifying_key(), req.expires_at),
            Err(RespondError::BadSignature)
        );
        // 3. Expired at now >= expires_at.
        prop_assert_eq!(
            respond(&peer_key, "peer-b", &req, &prober_key.verifying_key(), req.expires_at),
            Err(RespondError::Expired)
        );

        // 4. Honest respond and receive before timeout.
        let resp = match respond(&peer_key, "peer-b", &req, &prober_key.verifying_key(), now) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("respond failed: {err:?}"))),
        };
        prop_assert!(resp.preimage().starts_with(RESPONSE_DOMAIN));
        prop_assert_eq!(resp.request_digest, req.digest());

        prop_assert_eq!(prober.receive(&resp, now), Ok(()));
        prop_assert!(!prober.in_flight("peer-b"));
        prop_assert_eq!(prober.in_flight_count(), 0);
        prop_assert_eq!(prober.fresh_evidence_count(now), 1);

        let ev = match prober.evidence("peer-b", now) {
            Some(e) => e,
            None => return Err(TestCaseError::fail("expected fresh evidence after receive")),
        };
        prop_assert_eq!(ev.status, LinkStatus::Reachable);
        prop_assert_eq!(ev.observed_at, now);
        prop_assert_eq!(ev.expires_at, now.saturating_add(cfg.ttl));
        prop_assert!(ev.is_fresh(now));
        prop_assert_eq!(ev.remaining_ttl(now), cfg.ttl);
        prop_assert!(!ev.is_fresh(ev.expires_at));
        prop_assert_eq!(ev.remaining_ttl(ev.expires_at), 0);
        prop_assert_eq!(prober.evidence("peer-b", ev.expires_at), None);
    }

    /// Every tampered or late response is refused by `Prober::receive` with the
    /// exact `ProbeError` variant and leaves in-flight and evidence state untouched.
    #[test]
    fn receive_refuses_every_tamper_without_mutating_state(
        prober_seed in arb_bytes32(),
        peer_seed in arb_bytes32(),
        nonce in arb_bytes32(),
        cfg in arb_config(),
        now in 100_u64..=100_000_u64,
        byte_delta in 1_u8..=255_u8,
    ) {
        let prober_key = signing_key(prober_seed);
        let peer_key = signing_key(peer_seed);
        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), peer_key.verifying_key());

        let mut prober = match Prober::new(
            "peer-a".to_owned(),
            prober_key.clone(),
            "scope-main".to_owned(),
            cfg,
            peers,
            now,
        ) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("Prober::new failed: {err:?}"))),
        };
        let req = match prober.start("peer-b", nonce, now) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("start failed: {err:?}"))),
        };
        let resp = match respond(&peer_key, "peer-b", &req, &prober_key.verifying_key(), now) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("respond failed: {err:?}"))),
        };

        // Unsolicited (wrong responder)
        let mut r = resp.clone();
        r.responder = "peer-z".to_owned();
        prop_assert_eq!(prober.receive(&r, now), Err(ProbeError::Unsolicited));

        // WrongProber
        let mut r = resp.clone();
        r.prober = "peer-x".to_owned();
        prop_assert_eq!(prober.receive(&r, now), Err(ProbeError::WrongProber));

        // WrongScope
        let mut r = resp.clone();
        r.scope = "other-scope".to_owned();
        prop_assert_eq!(prober.receive(&r, now), Err(ProbeError::WrongScope));

        // WrongNonce
        let mut r = resp.clone();
        r.nonce[0] ^= byte_delta;
        prop_assert_eq!(prober.receive(&r, now), Err(ProbeError::WrongNonce));

        // WrongRequest
        let mut r = resp.clone();
        r.request_digest[0] ^= byte_delta;
        prop_assert_eq!(prober.receive(&r, now), Err(ProbeError::WrongRequest));

        // Late (at or after request.expires_at)
        prop_assert_eq!(prober.receive(&resp, req.expires_at), Err(ProbeError::Late));

        // BadTime: responded_at < sent_at and responded_at > now (re-signed so time check is reached)
        let mut r_early = resp.clone();
        r_early.responded_at = now - 1;
        r_early.signature = peer_key.sign(&r_early.preimage()).to_bytes();
        prop_assert_eq!(prober.receive(&r_early, now), Err(ProbeError::BadTime));

        let mut r_future = resp.clone();
        r_future.responded_at = now.saturating_add(1);
        r_future.signature = peer_key.sign(&r_future.preimage()).to_bytes();
        prop_assert_eq!(prober.receive(&r_future, now), Err(ProbeError::BadTime));

        // BadSignature
        let mut r_sig = resp.clone();
        r_sig.signature[0] ^= byte_delta;
        prop_assert_eq!(prober.receive(&r_sig, now), Err(ProbeError::BadSignature));

        // State was never mutated by any refusal.
        prop_assert!(prober.in_flight("peer-b"));
        prop_assert_eq!(prober.evidence("peer-b", now), None);
        prop_assert_eq!(prober.observation(now), None);
    }

    /// `expire` marks timed-out probes `Unreachable`, `observation` exports only
    /// fresh local links with the minimum `expires_at`, and `disable`/`enable`
    /// drops probe-derived state while preserving configured peers.
    #[test]
    fn expire_observation_partial_view_and_disable_enable_rollback(
        prober_seed in arb_bytes32(),
        peer1_seed in arb_bytes32(),
        peer2_seed in arb_bytes32(),
        nonce1 in arb_bytes32(),
        nonce2 in arb_bytes32(),
        now in 100_u64..=50_000_u64,
    ) {
        let prober_key = signing_key(prober_seed);
        let peer1_key = signing_key(peer1_seed);
        let peer2_key = signing_key(peer2_seed);
        let cfg = ProbeConfig {
            interval: 60,
            jitter: 10,
            timeout: 20,
            ttl: 100,
        };
        let mut peers = BTreeMap::new();
        peers.insert("peer-1".to_owned(), peer1_key.verifying_key());
        peers.insert("peer-2".to_owned(), peer2_key.verifying_key());

        let mut prober = match Prober::new(
            "prober".to_owned(),
            prober_key.clone(),
            "scope-a".to_owned(),
            cfg,
            peers,
            now,
        ) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("Prober::new failed: {err:?}"))),
        };

        let req1 = match prober.start("peer-1", nonce1, now) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("start peer-1 failed: {err:?}"))),
        };
        let _req2 = match prober.start("peer-2", nonce2, now) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("start peer-2 failed: {err:?}"))),
        };

        // peer-1 responds at now + 5; peer-2 times out at now + 20.
        let resp1 = match respond(&peer1_key, "peer-1", &req1, &prober_key.verifying_key(), now + 5) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("respond failed: {err:?}"))),
        };
        prop_assert_eq!(prober.receive(&resp1, now + 5), Ok(()));

        // Before timeout, expire removes nothing.
        prop_assert!(prober.expire(now + 19).is_empty());
        // At timeout, peer-2 is expired and recorded Unreachable at now + 20.
        prop_assert_eq!(prober.expire(now + 20), vec!["peer-2".to_owned()]);
        prop_assert_eq!(prober.in_flight_count(), 0);

        let obs = match prober.observation(now + 20) {
            Some(o) => o,
            None => return Err(TestCaseError::fail("expected RouteObservation")),
        };
        prop_assert_eq!(obs.observer, "prober");
        prop_assert_eq!(obs.scope, "scope-a");
        prop_assert_eq!(obs.observed_at, now + 20);
        // Minimum expires_at across peer-1 (now + 105) and peer-2 (now + 120) is now + 105.
        prop_assert_eq!(obs.expires_at, now + 105);
        prop_assert_eq!(obs.links.get("peer-1"), Some(&LinkStatus::Reachable));
        prop_assert_eq!(obs.links.get("peer-2"), Some(&LinkStatus::Unreachable));

        // Disable rollback clears in-flight & evidence but keeps configured peers.
        prober.disable();
        prop_assert!(!prober.is_enabled());
        prop_assert_eq!(prober.peer_count(), 2);
        prop_assert_eq!(prober.fresh_evidence_count(now + 20), 0);
        prop_assert_eq!(prober.observation(now + 20), None);
        prop_assert!(prober.due(now + 20).is_empty());
        prop_assert_eq!(prober.start("peer-1", nonce1, now + 20), Err(ProbeError::Disabled));

        // Re-enabling makes every configured peer due at the new timestamp.
        prober.enable(now + 30);
        prop_assert!(prober.is_enabled());
        prop_assert_eq!(prober.due(now + 29), Vec::<String>::new());
        prop_assert_eq!(prober.due(now + 30), vec!["peer-1".to_owned(), "peer-2".to_owned()]);
    }
}

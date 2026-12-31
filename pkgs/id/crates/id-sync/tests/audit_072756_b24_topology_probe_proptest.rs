//! Property-based tests for `id_sync::federation::slices::b24_topology_probe`
//! covering config validation, signed request/response round-trips, tamper
//! refusal without state mutation, expiry/unreachable transitions, and
//! rollback (`disable` / `enable`).
//!
//! Producer telemetry:
//! - Model: Gemini (runtime exposes generic `Gemini` only)
//! - Timestamp (UTC): 2026-12-31T07:27:56Z
//! - Timestamp (America/Chicago): 2026-12-31T01:27:56-06:00
//! - Selection seed: `897718a04858de6d` (Rank #3 `src/federation/slices/b24_topology_probe.rs`)

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b23_routing_state::LinkStatus;
use id_sync::federation::slices::b24_topology_probe::{
    ConfigError, Nonce, ProbeConfig, ProbeError, Prober, REQUEST_DOMAIN, RESPONSE_DOMAIN,
    RespondError, respond,
};
use proptest::prelude::*;

fn peer_id_strategy() -> impl Strategy<Value = String> {
    "peer-[a-z0-9]{1,10}"
}

fn scope_strategy() -> impl Strategy<Value = String> {
    "scope-[a-z0-9-]{1,12}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `Prober::new` rejects self-probing and zero `timeout`/`ttl` durations,
    /// and exposes stable lowercase error labels.
    #[test]
    fn config_validation_rejects_self_probe_and_zero_durations(
        me in peer_id_strategy(),
        other in peer_id_strategy(),
        scope in scope_strategy(),
        seed in any::<[u8; 32]>(),
        interval in any::<u64>(),
        jitter in any::<u64>(),
        positive in 1_u64..10_000_u64,
        now in any::<u64>(),
    ) {
        prop_assert_eq!(REQUEST_DOMAIN, b"id-sync/b24-probe-request/v1");
        prop_assert_eq!(RESPONSE_DOMAIN, b"id-sync/b24-probe-response/v1");
        prop_assert_eq!(ConfigError::SelfProbe.as_str(), "self_probe");
        prop_assert_eq!(ConfigError::ZeroDuration.as_str(), "zero_duration");
        prop_assert_eq!(RespondError::NotForMe.as_str(), "not_for_me");
        prop_assert_eq!(RespondError::BadSignature.as_str(), "bad_signature");
        prop_assert_eq!(RespondError::Expired.as_str(), "expired");
        prop_assert_eq!(ProbeError::BadSignature.as_str(), "bad_signature");

        let key = SigningKey::from_bytes(&seed);
        let mut self_peers = BTreeMap::new();
        self_peers.insert(me.clone(), key.verifying_key());
        let valid_cfg = ProbeConfig {
            interval,
            jitter,
            timeout: positive,
            ttl: positive,
        };
        prop_assert_eq!(
            Prober::new(me.clone(), key.clone(), scope.clone(), valid_cfg, self_peers, now).unwrap_err(),
            ConfigError::SelfProbe
        );

        let mut peers = BTreeMap::new();
        if other != me {
            peers.insert(other, key.verifying_key());
        }
        let zero_timeout = ProbeConfig { interval, jitter, timeout: 0, ttl: positive };
        let zero_ttl = ProbeConfig { interval, jitter, timeout: positive, ttl: 0 };
        prop_assert_eq!(
            Prober::new(me.clone(), key.clone(), scope.clone(), zero_timeout, peers.clone(), now).unwrap_err(),
            ConfigError::ZeroDuration
        );
        prop_assert_eq!(
            Prober::new(me, key, scope, zero_ttl, peers, now).unwrap_err(),
            ConfigError::ZeroDuration
        );
    }

    /// A valid `start -> respond -> receive` cycle clears `in_flight`, records
    /// `LinkStatus::Reachable` evidence with exact TTL bounds, emits a scoped
    /// `RouteObservation`, and rejects replaying the same response.
    #[test]
    fn probe_round_trip_records_reachable_evidence_and_rejects_replay(
        scope in scope_strategy(),
        prober_seed in any::<[u8; 32]>(),
        target_seed in any::<[u8; 32]>(),
        nonce in any::<Nonce>(),
        sent_at in 0_u64..1_000_000_u64,
        timeout in 2_u64..500_u64,
        ttl in 1_u64..1_000_u64,
        interval in 1_u64..500_u64,
        jitter in 0_u64..100_u64,
        delay_frac in 0_u64..100_u64,
    ) {
        let prober_key = SigningKey::from_bytes(&prober_seed);
        let target_key = SigningKey::from_bytes(&target_seed);
        let mut peers = BTreeMap::new();
        peers.insert("peer-target".to_owned(), target_key.verifying_key());

        let cfg = ProbeConfig { interval, jitter, timeout, ttl };
        let mut prober = Prober::new(
            "peer-me".to_owned(),
            prober_key.clone(),
            scope.clone(),
            cfg,
            peers,
            sent_at,
        )
        .unwrap();

        prop_assert!(prober.is_enabled());
        prop_assert_eq!(prober.peer_count(), 1);
        prop_assert_eq!(prober.due(sent_at), vec!["peer-target".to_owned()]);

        let req = prober.start("peer-target", nonce, sent_at).unwrap();
        prop_assert!(prober.in_flight("peer-target"));
        prop_assert_eq!(prober.in_flight_count(), 1);
        prop_assert_eq!(
            prober.start("peer-target", nonce, sent_at).unwrap_err(),
            ProbeError::InFlight
        );

        let reply_offset = delay_frac % timeout;
        let reply_at = sent_at + reply_offset;
        let resp = respond(
            &target_key,
            "peer-target",
            &req,
            &prober_key.verifying_key(),
            reply_at,
        )
        .unwrap();

        prop_assert!(prober.receive(&resp, reply_at).is_ok());
        prop_assert!(!prober.in_flight("peer-target"));
        prop_assert_eq!(prober.in_flight_count(), 0);
        prop_assert_eq!(prober.fresh_evidence_count(reply_at), 1);

        let ev = prober.evidence("peer-target", reply_at).unwrap();
        prop_assert_eq!(ev.status, LinkStatus::Reachable);
        prop_assert_eq!(ev.observed_at, reply_at);
        prop_assert_eq!(ev.expires_at, reply_at.saturating_add(ttl));
        prop_assert!(ev.is_fresh(reply_at));
        prop_assert_eq!(ev.remaining_ttl(reply_at), ttl);
        prop_assert!(!ev.is_fresh(ev.expires_at));
        prop_assert_eq!(ev.remaining_ttl(ev.expires_at), 0);

        let obs = prober.observation(reply_at).unwrap();
        prop_assert_eq!(obs.observer, "peer-me");
        prop_assert_eq!(obs.scope, scope);
        prop_assert_eq!(obs.expires_at, ev.expires_at);
        prop_assert_eq!(obs.links.get("peer-target"), Some(&LinkStatus::Reachable));

        // Replaying the same response is refused as unsolicited.
        prop_assert_eq!(
            prober.receive(&resp, reply_at).unwrap_err(),
            ProbeError::Unsolicited
        );
    }

    /// Tampering with any bound response field (prober, scope, nonce, digest,
    /// time, lateness, or signature) is refused with the exact `ProbeError`
    /// and leaves the in-flight probe intact.
    #[test]
    fn tampered_responses_are_refused_without_mutating_in_flight(
        scope in scope_strategy(),
        prober_seed in any::<[u8; 32]>(),
        target_seed in any::<[u8; 32]>(),
        nonce in any::<Nonce>(),
        sent_at in 10_u64..100_000_u64,
        timeout in 10_u64..1_000_u64,
        ttl in 10_u64..1_000_u64,
        flip_idx in 0_usize..64_usize,
    ) {
        let prober_key = SigningKey::from_bytes(&prober_seed);
        let target_key = SigningKey::from_bytes(&target_seed);
        let mut peers = BTreeMap::new();
        peers.insert("peer-target".to_owned(), target_key.verifying_key());

        let cfg = ProbeConfig { interval: 50, jitter: 10, timeout, ttl };
        let mut prober = Prober::new(
            "peer-me".to_owned(),
            prober_key.clone(),
            scope,
            cfg,
            peers,
            sent_at,
        )
        .unwrap();

        let req = prober.start("peer-target", nonce, sent_at).unwrap();
        let reply_at = sent_at + 1;
        let valid_resp = respond(
            &target_key,
            "peer-target",
            &req,
            &prober_key.verifying_key(),
            reply_at,
        )
        .unwrap();

        // Responder checks: wrong target, bad signature, expired.
        prop_assert_eq!(
            respond(&target_key, "peer-other", &req, &prober_key.verifying_key(), reply_at).unwrap_err(),
            RespondError::NotForMe
        );
        let mut bad_req = req.clone();
        bad_req.signature[flip_idx] ^= 0xFF;
        prop_assert_eq!(
            respond(&target_key, "peer-target", &bad_req, &prober_key.verifying_key(), reply_at).unwrap_err(),
            RespondError::BadSignature
        );
        prop_assert_eq!(
            respond(&target_key, "peer-target", &req, &prober_key.verifying_key(), req.expires_at).unwrap_err(),
            RespondError::Expired
        );

        // Prober checks: each tampered response fails and keeps in_flight intact.
        let mut wrong_prober = valid_resp.clone();
        wrong_prober.prober = "peer-other".to_owned();
        prop_assert_eq!(prober.receive(&wrong_prober, reply_at).unwrap_err(), ProbeError::WrongProber);

        let mut wrong_scope = valid_resp.clone();
        wrong_scope.scope = "different-scope".to_owned();
        prop_assert_eq!(prober.receive(&wrong_scope, reply_at).unwrap_err(), ProbeError::WrongScope);

        let mut wrong_nonce = valid_resp.clone();
        wrong_nonce.nonce[0] ^= 0x01;
        prop_assert_eq!(prober.receive(&wrong_nonce, reply_at).unwrap_err(), ProbeError::WrongNonce);

        let mut wrong_digest = valid_resp.clone();
        wrong_digest.request_digest[0] ^= 0x01;
        prop_assert_eq!(prober.receive(&wrong_digest, reply_at).unwrap_err(), ProbeError::WrongRequest);

        prop_assert_eq!(prober.receive(&valid_resp, req.expires_at).unwrap_err(), ProbeError::Late);

        let mut early_time = valid_resp.clone();
        early_time.responded_at = sent_at - 1;
        prop_assert_eq!(prober.receive(&early_time, reply_at).unwrap_err(), ProbeError::BadTime);

        let mut future_time = valid_resp.clone();
        future_time.responded_at = reply_at + 1;
        prop_assert_eq!(prober.receive(&future_time, reply_at).unwrap_err(), ProbeError::BadTime);

        let mut bad_sig = valid_resp.clone();
        bad_sig.signature[flip_idx] ^= 0x80;
        prop_assert_eq!(prober.receive(&bad_sig, reply_at).unwrap_err(), ProbeError::BadSignature);

        // Still in flight, so the authentic response still succeeds.
        prop_assert!(prober.in_flight("peer-target"));
        prop_assert!(prober.receive(&valid_resp, reply_at).is_ok());
    }

    /// Expiring a timed-out probe records `LinkStatus::Unreachable`; `disable`
    /// drops all in-flight and evidence state while preserving configured peers,
    /// and `enable(now)` makes all peers immediately due again.
    #[test]
    fn expire_marks_unreachable_and_disable_enable_resets_state(
        scope in scope_strategy(),
        prober_seed in any::<[u8; 32]>(),
        target_seed in any::<[u8; 32]>(),
        nonce in any::<Nonce>(),
        sent_at in 0_u64..100_000_u64,
        timeout in 1_u64..500_u64,
        ttl in 1_u64..500_u64,
    ) {
        let prober_key = SigningKey::from_bytes(&prober_seed);
        let target_key = SigningKey::from_bytes(&target_seed);
        let mut peers = BTreeMap::new();
        peers.insert("peer-target".to_owned(), target_key.verifying_key());

        let cfg = ProbeConfig { interval: 100, jitter: 0, timeout, ttl };
        let mut prober = Prober::new(
            "peer-me".to_owned(),
            prober_key,
            scope,
            cfg,
            peers,
            sent_at,
        )
        .unwrap();

        let req = prober.start("peer-target", nonce, sent_at).unwrap();
        let expired = prober.expire(req.expires_at);
        prop_assert_eq!(expired, vec!["peer-target".to_owned()]);
        prop_assert!(!prober.in_flight("peer-target"));
        let ev = prober.evidence("peer-target", req.expires_at).unwrap();
        prop_assert_eq!(ev.status, LinkStatus::Unreachable);

        prober.disable();
        prop_assert!(!prober.is_enabled());
        prop_assert_eq!(prober.peer_count(), 1);
        prop_assert_eq!(prober.fresh_evidence_count(req.expires_at), 0);
        prop_assert!(prober.due(req.expires_at).is_empty());
        prop_assert!(prober.observation(req.expires_at).is_none());
        prop_assert_eq!(
            prober.start("peer-target", nonce, req.expires_at).unwrap_err(),
            ProbeError::Disabled
        );

        let resume_at = req.expires_at.saturating_add(10);
        prober.enable(resume_at);
        prop_assert!(prober.is_enabled());
        prop_assert_eq!(prober.due(resume_at), vec!["peer-target".to_owned()]);
    }
}

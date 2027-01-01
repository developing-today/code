//! Property-based invariant tests for `id_sync::federation::slices::b24_topology_probe`.
//!
//! Strictly additive suite exercising:
//! - `Prober::new` validation (`ConfigError::SelfProbe`, `ConfigError::ZeroDuration`)
//!   and initial `due` set.
//! - `respond` error precedence (`NotForMe` -> `BadSignature` -> `Expired`) and
//!   digest/nonce/scope binding.
//! - `Prober::receive` fail-closed refusal across all `ProbeError` variants
//!   (`Unsolicited`, `WrongProber`, `WrongScope`, `WrongNonce`, `WrongRequest`,
//!   `Late`, `BadTime`, `BadSignature`) without mutating in-flight or evidence state.
//! - `Prober::expire` unreachable recording and `Prober::observation` minimum-expiry
//!   and partial-freshness invariants.
//! - `Prober::disable` / `Prober::enable` rollback and `u64::MAX` jitter/timestamp
//!   saturation safety.
//! - `REQUEST_DOMAIN` / `RESPONSE_DOMAIN` separation, `ProbeRequest::digest`
//!   sensitivity, and `Evidence::{is_fresh, remaining_ttl}`.
//!
//! Refs #10265, #9110.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use ed25519_dalek::{SigningKey, VerifyingKey};
use id_sync::federation::slices::b23_routing_state::LinkStatus;
use id_sync::federation::slices::b24_topology_probe::{
    ConfigError, Evidence, Nonce, ProbeConfig, ProbeError, Prober, REQUEST_DOMAIN, RESPONSE_DOMAIN,
    RespondError, respond,
};
use proptest::prelude::*;

fn signing_key(tag: u8) -> SigningKey {
    let mut bytes = [0_u8; 32];
    bytes[0] = tag;
    bytes[15] = tag.wrapping_mul(31).wrapping_add(7);
    bytes[31] = tag.wrapping_mul(67).wrapping_add(13);
    SigningKey::from_bytes(&bytes)
}

fn peer_map(tags: &[u8]) -> BTreeMap<String, VerifyingKey> {
    tags.iter()
        .map(|t| (format!("peer-{t}"), signing_key(*t).verifying_key()))
        .collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn config_validation_rejects_self_probe_and_zero_durations(
        me_tag in 1_u8..10_u8,
        other_tags in prop::collection::btree_set(10_u8..30_u8, 1..=4),
        interval in 0_u64..100_u64,
        jitter in 0_u64..100_u64,
        timeout in 1_u64..100_u64,
        ttl in 1_u64..200_u64,
        now in 0_u64..10_000_u64,
    ) {
        let me = format!("peer-{me_tag}");
        let me_key = signing_key(me_tag);
        let others: Vec<u8> = other_tags.iter().copied().collect();

        // SelfProbe takes precedence even when timeout == 0 && ttl == 0.
        let mut with_self = peer_map(&others);
        with_self.insert(me.clone(), me_key.verifying_key());
        let zero_cfg = ProbeConfig { interval, jitter, timeout: 0, ttl: 0 };
        prop_assert_eq!(
            Prober::new(me.clone(), me_key.clone(), "scope".to_owned(), zero_cfg, with_self, now).err(),
            Some(ConfigError::SelfProbe)
        );

        // Zero timeout or zero ttl returns ZeroDuration.
        let clean_peers = peer_map(&others);
        prop_assert_eq!(
            Prober::new(
                me.clone(),
                me_key.clone(),
                "scope".to_owned(),
                ProbeConfig { interval, jitter, timeout: 0, ttl },
                clean_peers.clone(),
                now,
            ).err(),
            Some(ConfigError::ZeroDuration)
        );
        prop_assert_eq!(
            Prober::new(
                me.clone(),
                me_key.clone(),
                "scope".to_owned(),
                ProbeConfig { interval, jitter, timeout, ttl: 0 },
                clean_peers.clone(),
                now,
            ).err(),
            Some(ConfigError::ZeroDuration)
        );

        // Valid config succeeds with all peers initially due at `now`.
        let valid_cfg = ProbeConfig { interval, jitter, timeout, ttl };
        let prober = match Prober::new(me, me_key, "scope".to_owned(), valid_cfg, clean_peers.clone(), now) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("unexpected config error: {err:?}"))),
        };
        prop_assert!(prober.is_enabled());
        prop_assert_eq!(prober.peer_count(), clean_peers.len());
        prop_assert_eq!(prober.in_flight_count(), 0);
        prop_assert_eq!(prober.fresh_evidence_count(now), 0);
        let expected_due: Vec<String> = clean_peers.keys().cloned().collect();
        prop_assert_eq!(prober.due(now), expected_due);
    }

    #[test]
    fn respond_enforces_target_signature_and_expiry_precedence(
        nonce in any::<Nonce>(),
        now in 100_u64..10_000_u64,
        timeout in 2_u64..500_u64,
        sig_idx in 0_usize..64_usize,
        bit_shift in 0_u8..8_u8,
    ) {
        let prober_key = signing_key(1);
        let peer_key = signing_key(2);
        let wrong_key = signing_key(3);
        let peers = peer_map(&[2]);
        let cfg = ProbeConfig { interval: 30, jitter: 5, timeout, ttl: 100 };

        let mut prober = match Prober::new(
            "peer-1".to_owned(),
            prober_key.clone(),
            "scope-a".to_owned(),
            cfg,
            peers,
            now,
        ) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("prober init failed: {err:?}"))),
        };
        let req = match prober.start("peer-2", nonce, now) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("start failed: {err:?}"))),
        };

        // NotForMe beats BadSignature and Expired.
        let mut bad_sig_req = req.clone();
        bad_sig_req.signature[sig_idx] ^= 1_u8 << bit_shift;
        prop_assert_eq!(
            respond(&peer_key, "peer-other", &bad_sig_req, &wrong_key.verifying_key(), req.expires_at + 10),
            Err(RespondError::NotForMe)
        );

        // BadSignature beats Expired.
        prop_assert_eq!(
            respond(&peer_key, "peer-2", &bad_sig_req, &prober_key.verifying_key(), req.expires_at + 10),
            Err(RespondError::BadSignature)
        );
        prop_assert_eq!(
            respond(&peer_key, "peer-2", &req, &wrong_key.verifying_key(), req.expires_at + 10),
            Err(RespondError::BadSignature)
        );

        // Expired at expires_at.
        prop_assert_eq!(
            respond(&peer_key, "peer-2", &req, &prober_key.verifying_key(), req.expires_at),
            Err(RespondError::Expired)
        );

        // Valid response binds responder, prober, scope, nonce, and request_digest.
        let resp_time = now + 1;
        let resp = match respond(&peer_key, "peer-2", &req, &prober_key.verifying_key(), resp_time) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("respond failed: {err:?}"))),
        };
        prop_assert_eq!(&resp.responder, "peer-2");
        prop_assert_eq!(&resp.prober, "peer-1");
        prop_assert_eq!(&resp.scope, "scope-a");
        prop_assert_eq!(resp.nonce, nonce);
        prop_assert_eq!(resp.request_digest, req.digest());
        prop_assert_eq!(resp.responded_at, resp_time);
    }

    #[test]
    fn prober_receive_enforces_all_error_variants_without_mutating_state(
        nonce in any::<Nonce>(),
        now in 100_u64..10_000_u64,
        timeout in 5_u64..500_u64,
        ttl in 10_u64..500_u64,
    ) {
        let prober_key = signing_key(1);
        let peer_key = signing_key(2);
        let peers = peer_map(&[2]);
        let cfg = ProbeConfig { interval: 30, jitter: 5, timeout, ttl };

        let mut prober = match Prober::new(
            "peer-1".to_owned(),
            prober_key.clone(),
            "scope-a".to_owned(),
            cfg,
            peers,
            now,
        ) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("prober init failed: {err:?}"))),
        };

        // UnknownPeer on start.
        prop_assert_eq!(prober.start("peer-99", nonce, now), Err(ProbeError::UnknownPeer));

        let req = match prober.start("peer-2", nonce, now) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("start failed: {err:?}"))),
        };
        // Duplicate in-flight probe refused.
        prop_assert_eq!(prober.start("peer-2", nonce, now), Err(ProbeError::InFlight));

        let resp_time = now + 2;
        let valid_resp = match respond(&peer_key, "peer-2", &req, &prober_key.verifying_key(), resp_time) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("respond failed: {err:?}"))),
        };

        // Unsolicited responder.
        let mut unsolicited = valid_resp.clone();
        unsolicited.responder = "peer-99".to_owned();
        prop_assert_eq!(prober.receive(&unsolicited, resp_time), Err(ProbeError::Unsolicited));

        // WrongProber.
        let mut wrong_prober = valid_resp.clone();
        wrong_prober.prober = "peer-other".to_owned();
        prop_assert_eq!(prober.receive(&wrong_prober, resp_time), Err(ProbeError::WrongProber));

        // WrongScope.
        let mut wrong_scope = valid_resp.clone();
        wrong_scope.scope = "scope-other".to_owned();
        prop_assert_eq!(prober.receive(&wrong_scope, resp_time), Err(ProbeError::WrongScope));

        // WrongNonce.
        let mut wrong_nonce = valid_resp.clone();
        wrong_nonce.nonce[0] ^= 0xff;
        prop_assert_eq!(prober.receive(&wrong_nonce, resp_time), Err(ProbeError::WrongNonce));

        // WrongRequest.
        let mut wrong_req = valid_resp.clone();
        wrong_req.request_digest[0] ^= 0xff;
        prop_assert_eq!(prober.receive(&wrong_req, resp_time), Err(ProbeError::WrongRequest));

        // Late.
        prop_assert_eq!(prober.receive(&valid_resp, req.expires_at), Err(ProbeError::Late));

        // BadTime: responded_at < sent_at and responded_at > now.
        let mut early_time = valid_resp.clone();
        early_time.responded_at = now - 1;
        prop_assert_eq!(prober.receive(&early_time, resp_time), Err(ProbeError::BadTime));
        prop_assert_eq!(prober.receive(&valid_resp, resp_time - 1), Err(ProbeError::BadTime));

        // BadSignature.
        let mut bad_sig = valid_resp.clone();
        bad_sig.signature[0] ^= 0x01;
        prop_assert_eq!(prober.receive(&bad_sig, resp_time), Err(ProbeError::BadSignature));

        // None of the refusals mutated state.
        prop_assert!(prober.in_flight("peer-2"));
        prop_assert_eq!(prober.evidence("peer-2", resp_time), None);

        // Genuine response succeeds and records Reachable evidence.
        prop_assert_eq!(prober.receive(&valid_resp, resp_time), Ok(()));
        prop_assert!(!prober.in_flight("peer-2"));
        prop_assert_eq!(
            prober.evidence("peer-2", resp_time),
            Some(Evidence {
                status: LinkStatus::Reachable,
                observed_at: resp_time,
                expires_at: resp_time.saturating_add(ttl),
            })
        );
    }

    #[test]
    fn prober_expire_marks_unreachable_and_observation_uses_min_expiry(
        nonce_a in any::<Nonce>(),
        nonce_b in any::<Nonce>(),
        timeout in 5_u64..50_u64,
        ttl in 50_u64..200_u64,
    ) {
        let prober_key = signing_key(1);
        let peer_b_key = signing_key(3);
        let peers = peer_map(&[2, 3]);
        let cfg = ProbeConfig { interval: 30, jitter: 5, timeout, ttl };

        let mut prober = match Prober::new(
            "peer-1".to_owned(),
            prober_key.clone(),
            "scope-obs".to_owned(),
            cfg,
            peers,
            100,
        ) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("prober init failed: {err:?}"))),
        };

        // Start peer-2 at t=100 (will time out at 100+timeout) and peer-3 at t=102 (will reply at 103).
        let req_a = match prober.start("peer-2", nonce_a, 100) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("start peer-2 failed: {err:?}"))),
        };
        let req_b = match prober.start("peer-3", nonce_b, 102) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("start peer-3 failed: {err:?}"))),
        };
        let resp_b = match respond(&peer_b_key, "peer-3", &req_b, &prober_key.verifying_key(), 103) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("respond peer-3 failed: {err:?}"))),
        };
        prop_assert_eq!(prober.receive(&resp_b, 103), Ok(()));

        // Expire at req_a.expires_at marks peer-2 Unreachable with observed_at == req_a.expires_at.
        let expired_peers = prober.expire(req_a.expires_at);
        prop_assert_eq!(expired_peers, vec!["peer-2".to_owned()]);
        prop_assert_eq!(prober.in_flight_count(), 0);

        let check_now = req_a.expires_at;
        let obs = match prober.observation(check_now) {
            Some(o) => o,
            None => return Err(TestCaseError::fail("expected non-empty observation")),
        };
        let exp_b = 103_u64.saturating_add(ttl);
        let exp_a = req_a.expires_at.saturating_add(ttl);
        prop_assert_eq!(&obs.observer, "peer-1");
        prop_assert_eq!(&obs.scope, "scope-obs");
        prop_assert_eq!(obs.observed_at, check_now);
        prop_assert_eq!(obs.expires_at, exp_a.min(exp_b));
        prop_assert_eq!(obs.links.get("peer-2"), Some(&LinkStatus::Unreachable));
        prop_assert_eq!(obs.links.get("peer-3"), Some(&LinkStatus::Reachable));

        // Once both expire, observation returns None.
        prop_assert_eq!(prober.observation(exp_a.max(exp_b)), None);
    }

    #[test]
    fn prober_disable_enable_rollback_and_u64_max_saturation(
        nonce in any::<Nonce>(),
        near_max in (u64::MAX - 20)..=u64::MAX,
    ) {
        let prober_key = signing_key(1);
        let peers = peer_map(&[2]);
        // Exercise u64::MAX jitter and near-u64::MAX timestamps for overflow safety.
        let cfg = ProbeConfig {
            interval: u64::MAX,
            jitter: u64::MAX,
            timeout: 100,
            ttl: 100,
        };
        let mut prober = match Prober::new(
            "peer-1".to_owned(),
            prober_key,
            "scope-sat".to_owned(),
            cfg,
            peers,
            near_max,
        ) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("prober init failed: {err:?}"))),
        };

        let req = match prober.start("peer-2", nonce, near_max) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("start near u64::MAX failed: {err:?}"))),
        };
        prop_assert_eq!(req.expires_at, u64::MAX);
        prop_assert_eq!(prober.in_flight_count(), 1);

        // Disable drops in-flight and evidence, blocks start/due, keeps peers.
        prober.disable();
        prop_assert!(!prober.is_enabled());
        prop_assert_eq!(prober.peer_count(), 1);
        prop_assert_eq!(prober.in_flight_count(), 0);
        prop_assert!(prober.due(near_max).is_empty());
        prop_assert_eq!(prober.start("peer-2", nonce, near_max), Err(ProbeError::Disabled));

        // Enable makes all configured peers due immediately at re-enable time.
        prober.enable(500);
        prop_assert!(prober.is_enabled());
        prop_assert_eq!(prober.due(500), vec!["peer-2".to_owned()]);
    }

    #[test]
    fn preimage_domains_digest_sensitivity_and_evidence_ttl(
        nonce_1 in any::<Nonce>(),
        nonce_2 in any::<Nonce>(),
        observed_at in 0_u64..10_000_u64,
        ttl in 1_u64..10_000_u64,
        query_now in 0_u64..25_000_u64,
    ) {
        prop_assume!(nonce_1 != nonce_2);

        let prober_key = signing_key(1);
        let peer_key = signing_key(2);
        let peers = peer_map(&[2]);
        let cfg = ProbeConfig { interval: 10, jitter: 0, timeout: 20, ttl };

        let mut p1 = match Prober::new("peer-1".to_owned(), prober_key.clone(), "s".to_owned(), cfg, peers.clone(), 100) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("p1 init: {err:?}"))),
        };
        let mut p2 = match Prober::new("peer-1".to_owned(), prober_key.clone(), "s".to_owned(), cfg, peers, 100) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("p2 init: {err:?}"))),
        };

        let r1 = match p1.start("peer-2", nonce_1, 100) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("r1 start: {err:?}"))),
        };
        let r2 = match p2.start("peer-2", nonce_2, 100) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("r2 start: {err:?}"))),
        };

        prop_assert!(r1.preimage().starts_with(REQUEST_DOMAIN));
        prop_assert_ne!(r1.digest(), r2.digest());

        let resp1 = match respond(&peer_key, "peer-2", &r1, &prober_key.verifying_key(), 105) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("resp1: {err:?}"))),
        };
        prop_assert!(resp1.preimage().starts_with(RESPONSE_DOMAIN));
        prop_assert_ne!(r1.preimage(), resp1.preimage());

        let ev = Evidence {
            status: LinkStatus::Reachable,
            observed_at,
            expires_at: observed_at.saturating_add(ttl),
        };
        prop_assert_eq!(ev.is_fresh(query_now), query_now < ev.expires_at);
        prop_assert_eq!(ev.remaining_ttl(query_now), ev.expires_at.saturating_sub(query_now));
    }
}

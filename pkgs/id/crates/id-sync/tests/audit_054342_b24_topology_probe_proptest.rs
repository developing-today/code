//! Property-based audit tests for `id_sync::federation::slices::b24_topology_probe`
//! (`Refs #10265`, `Refs #9110`).
//!
//! Strictly additive integration suite verifying:
//! - Domain-separated length-prefixed preimage encoding and digest sensitivity
//! - `respond()` error precedence (`NotForMe` > `BadSignature` > `Expired`) and Ed25519 signing
//! - `Prober::new()` validation (`SelfProbe`, `ZeroDuration`) and initial due-set invariants
//! - `Prober::start()` deterministic nonce-derived jitter and `u64::MAX` saturation safety
//! - `Prober::receive()` atomic refusal across all `ProbeError` variants (no state mutation)
//! - `Prober::expire()`, `Evidence::{is_fresh, remaining_ttl}`, and `Prober::observation()`
//!   minimum-expiry aggregation
//! - `Prober::{disable, enable}` rollback clearing ephemeral state while preserving configured peers

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::{Signer, SigningKey, VerifyingKey};
use id_sync::federation::slices::b23_routing_state::LinkStatus;
use id_sync::federation::slices::b24_topology_probe::{
    ConfigError, Nonce, ProbeConfig, ProbeError, ProbeRequest, ProbeResponse, Prober,
    REQUEST_DOMAIN, RESPONSE_DOMAIN, RespondError, respond,
};
use proptest::prelude::*;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn peer_map(entries: &[(&str, u8)]) -> BTreeMap<String, VerifyingKey> {
    entries
        .iter()
        .map(|(name, seed)| ((*name).to_owned(), signing_key(*seed).verifying_key()))
        .collect()
}

fn arb_ident() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,12}"
}

fn arb_nonce() -> impl Strategy<Value = Nonce> {
    prop::array::uniform32(any::<u8>())
}

#[test]
fn error_as_str_labels_are_unique_non_empty_lowercase_ascii() {
    let respond_labels = [
        RespondError::NotForMe.as_str(),
        RespondError::BadSignature.as_str(),
        RespondError::Expired.as_str(),
    ];
    let respond_set: BTreeSet<&str> = respond_labels.iter().copied().collect();
    assert_eq!(respond_set.len(), respond_labels.len());

    let probe_labels = [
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
    ];
    let probe_set: BTreeSet<&str> = probe_labels.iter().copied().collect();
    assert_eq!(probe_set.len(), probe_labels.len());

    let config_labels = [
        ConfigError::SelfProbe.as_str(),
        ConfigError::ZeroDuration.as_str(),
    ];
    let config_set: BTreeSet<&str> = config_labels.iter().copied().collect();
    assert_eq!(config_set.len(), config_labels.len());

    for label in respond_labels
        .into_iter()
        .chain(probe_labels)
        .chain(config_labels)
    {
        assert!(!label.is_empty());
        assert!(
            label
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b == b'_')
        );
    }
}

proptest! {
    #[test]
    fn preimage_length_prefixing_prevents_field_boundary_collisions(
        a1 in arb_ident(),
        b1 in arb_ident(),
        c1 in arb_ident(),
        a2 in arb_ident(),
        b2 in arb_ident(),
        c2 in arb_ident(),
        nonce in arb_nonce(),
        sent_at in any::<u64>(),
        expires_at in any::<u64>(),
        flip_idx in 0usize..64,
        flip_mask in 1u8..=u8::MAX,
    ) {
        let req1 = ProbeRequest {
            prober: a1.clone(),
            target: b1.clone(),
            scope: c1.clone(),
            nonce,
            sent_at,
            expires_at,
            signature: [0x11; 64],
        };
        let req2 = ProbeRequest {
            prober: a2.clone(),
            target: b2.clone(),
            scope: c2.clone(),
            nonce,
            sent_at,
            expires_at,
            signature: [0x11; 64],
        };

        let pre1 = req1.preimage();
        let pre2 = req2.preimage();
        prop_assert!(pre1.starts_with(REQUEST_DOMAIN));
        prop_assert!(pre2.starts_with(REQUEST_DOMAIN));
        if (a1.as_str(), b1.as_str(), c1.as_str()) != (a2.as_str(), b2.as_str(), c2.as_str()) {
            prop_assert_ne!(&pre1, &pre2);
            prop_assert_ne!(req1.digest(), req2.digest());
        } else {
            prop_assert_eq!(&pre1, &pre2);
            prop_assert_eq!(req1.digest(), req2.digest());
        }

        let mut req_flipped = req1.clone();
        req_flipped.signature[flip_idx] ^= flip_mask;
        prop_assert_eq!(req1.preimage(), req_flipped.preimage());
        prop_assert_ne!(req1.digest(), req_flipped.digest());

        let resp1 = ProbeResponse {
            responder: a1.clone(),
            prober: b1.clone(),
            scope: c1.clone(),
            nonce,
            request_digest: req1.digest(),
            responded_at: sent_at,
            signature: [0x22; 64],
        };
        let resp2 = ProbeResponse {
            responder: a2.clone(),
            prober: b2.clone(),
            scope: c2.clone(),
            nonce,
            request_digest: req1.digest(),
            responded_at: sent_at,
            signature: [0x22; 64],
        };
        let rpre1 = resp1.preimage();
        let rpre2 = resp2.preimage();
        prop_assert!(rpre1.starts_with(RESPONSE_DOMAIN));
        prop_assert_ne!(&pre1, &rpre1);
        if (a1.as_str(), b1.as_str(), c1.as_str()) != (a2.as_str(), b2.as_str(), c2.as_str()) {
            prop_assert_ne!(rpre1, rpre2);
        } else {
            prop_assert_eq!(rpre1, rpre2);
        }
    }

    #[test]
    fn respond_enforces_error_precedence_and_roundtrips(
        scope in arb_ident(),
        nonce in arb_nonce(),
        sent_at in 0u64..10_000_000,
        timeout in 1u64..10_000,
        offset in 0u64..20_000,
        flip_idx in 0usize..64,
        flip_mask in 1u8..=u8::MAX,
    ) {
        let prober_key = signing_key(1);
        let responder_key = signing_key(2);
        let expires_at = sent_at.saturating_add(timeout);

        let mut req = ProbeRequest {
            prober: "node-a".to_owned(),
            target: "node-b".to_owned(),
            scope: scope.clone(),
            nonce,
            sent_at,
            expires_at,
            signature: [0; 64],
        };
        req.signature = prober_key.sign(&req.preimage()).to_bytes();

        // Precedence 1: NotForMe wins even when signature is invalid AND expired.
        let mut bad_sig_req = req.clone();
        bad_sig_req.signature[flip_idx] ^= flip_mask;
        let err_not_for_me = respond(
            &responder_key,
            "node-c",
            &bad_sig_req,
            &prober_key.verifying_key(),
            expires_at.saturating_add(1),
        );
        prop_assert_eq!(err_not_for_me, Err(RespondError::NotForMe));

        // Precedence 2: BadSignature wins even when expired.
        let err_bad_sig = respond(
            &responder_key,
            "node-b",
            &bad_sig_req,
            &prober_key.verifying_key(),
            expires_at.saturating_add(1),
        );
        prop_assert_eq!(err_bad_sig, Err(RespondError::BadSignature));

        // Precedence 3: Expired when now >= expires_at; Ok when now < expires_at.
        let now = sent_at.saturating_add(offset);
        let res = respond(
            &responder_key,
            "node-b",
            &req,
            &prober_key.verifying_key(),
            now,
        );
        if now >= expires_at {
            prop_assert_eq!(res, Err(RespondError::Expired));
        } else {
            let resp = res.unwrap();
            prop_assert_eq!(resp.responder.as_str(), "node-b");
            prop_assert_eq!(resp.prober.as_str(), "node-a");
            prop_assert_eq!(resp.scope, scope);
            prop_assert_eq!(resp.nonce, nonce);
            prop_assert_eq!(resp.request_digest, req.digest());
            prop_assert_eq!(resp.responded_at, now);
        }
    }

    #[test]
    fn prober_new_validation_and_initial_due_invariant(
        interval in any::<u64>(),
        jitter in any::<u64>(),
        timeout in 0u64..100,
        ttl in 0u64..100,
        include_self in any::<bool>(),
        now in any::<u64>(),
    ) {
        let mut peers = peer_map(&[("peer-1", 11), ("peer-2", 12)]);
        if include_self {
            peers.insert("self-node".to_owned(), signing_key(1).verifying_key());
        }
        let cfg = ProbeConfig {
            interval,
            jitter,
            timeout,
            ttl,
        };
        let created = Prober::new(
            "self-node".to_owned(),
            signing_key(1),
            "mesh".to_owned(),
            cfg,
            peers.clone(),
            now,
        );

        if include_self {
            prop_assert_eq!(created.unwrap_err(), ConfigError::SelfProbe);
        } else if timeout == 0 || ttl == 0 {
            prop_assert_eq!(created.unwrap_err(), ConfigError::ZeroDuration);
        } else {
            let prober = created.unwrap();
            prop_assert!(prober.is_enabled());
            prop_assert_eq!(prober.peer_count(), peers.len());
            prop_assert_eq!(prober.in_flight_count(), 0);
            prop_assert_eq!(prober.fresh_evidence_count(now), 0);
            prop_assert!(prober.observation(now).is_none());

            let expected_due: Vec<String> = peers.keys().cloned().collect();
            prop_assert_eq!(prober.due(now), expected_due);
            if now > 0 {
                prop_assert!(prober.due(now - 1).is_empty());
            }
        }
    }

    #[test]
    fn start_jitter_and_u64_max_saturation_never_panic(
        interval in prop_oneof![any::<u64>(), Just(u64::MAX), Just(0u64)],
        jitter in prop_oneof![any::<u64>(), Just(u64::MAX), Just(0u64)],
        timeout in prop_oneof![1u64..10_000, Just(u64::MAX)],
        ttl in prop_oneof![1u64..10_000, Just(u64::MAX)],
        now in prop_oneof![any::<u64>(), Just(u64::MAX), Just(0u64)],
        nonce in arb_nonce(),
    ) {
        let cfg = ProbeConfig {
            interval,
            jitter,
            timeout,
            ttl,
        };
        let mut prober = Prober::new(
            "me".to_owned(),
            signing_key(1),
            "scope-sat".to_owned(),
            cfg,
            peer_map(&[("peer-x", 2)]),
            0,
        )
        .unwrap();

        prop_assert_eq!(
            prober.start("unknown-peer", nonce, now),
            Err(ProbeError::UnknownPeer)
        );
        prop_assert_eq!(prober.in_flight_count(), 0);

        let req = prober.start("peer-x", nonce, now).unwrap();
        prop_assert_eq!(req.sent_at, now);
        prop_assert_eq!(req.expires_at, now.saturating_add(timeout));
        prop_assert!(prober.in_flight("peer-x"));
        prop_assert_eq!(prober.in_flight_count(), 1);
        prop_assert!(prober.due(u64::MAX).is_empty());

        // Second start while in flight is refused.
        prop_assert_eq!(
            prober.start("peer-x", nonce, now),
            Err(ProbeError::InFlight)
        );

        // Verify deterministic next_due calculation via expire + due.
        let mut head = [0u8; 8];
        head.copy_from_slice(&nonce[..8]);
        let expected_jitter = u64::from_be_bytes(head) % jitter.saturating_add(1);
        let expected_next_due = now
            .saturating_add(interval)
            .saturating_add(expected_jitter);

        let expired = prober.expire(req.expires_at);
        prop_assert_eq!(expired, vec!["peer-x".to_owned()]);
        prop_assert_eq!(prober.in_flight_count(), 0);
        prop_assert_eq!(prober.due(expected_next_due), vec!["peer-x".to_owned()]);
        if expected_next_due > 0 {
            prop_assert!(prober.due(expected_next_due - 1).is_empty());
        }
    }

    #[test]
    fn receive_rejects_tampered_responses_without_mutating_state(
        scope in arb_ident(),
        nonce in arb_nonce(),
        sent_at in 10u64..100_000,
        timeout in 2u64..5_000,
        ttl in 1u64..5_000,
        flip_idx in 0usize..64,
        flip_mask in 1u8..=u8::MAX,
    ) {
        let prober_key = signing_key(10);
        let peer_key = signing_key(20);
        let cfg = ProbeConfig {
            interval: 100,
            jitter: 10,
            timeout,
            ttl,
        };
        let mut prober = Prober::new(
            "prober".to_owned(),
            prober_key.clone(),
            scope,
            cfg,
            peer_map(&[("target", 20)]),
            sent_at,
        )
        .unwrap();

        let req = prober.start("target", nonce, sent_at).unwrap();
        let respond_at = sent_at + 1;
        let honest = respond(
            &peer_key,
            "target",
            &req,
            &prober_key.verifying_key(),
            respond_at,
        )
        .unwrap();

        // 1. Unsolicited responder
        let mut r_unsolicited = honest.clone();
        r_unsolicited.responder = "ghost".to_owned();
        prop_assert_eq!(
            prober.receive(&r_unsolicited, respond_at),
            Err(ProbeError::Unsolicited)
        );

        // 2. WrongProber
        let mut r_prober = honest.clone();
        r_prober.prober = "other-prober".to_owned();
        prop_assert_eq!(
            prober.receive(&r_prober, respond_at),
            Err(ProbeError::WrongProber)
        );

        // 3. WrongScope
        let mut r_scope = honest.clone();
        r_scope.scope.push_str("-other");
        prop_assert_eq!(
            prober.receive(&r_scope, respond_at),
            Err(ProbeError::WrongScope)
        );

        // 4. WrongNonce
        let mut r_nonce = honest.clone();
        r_nonce.nonce[0] ^= 0xFF;
        prop_assert_eq!(
            prober.receive(&r_nonce, respond_at),
            Err(ProbeError::WrongNonce)
        );

        // 5. WrongRequest
        let mut r_digest = honest.clone();
        r_digest.request_digest[0] ^= 0xFF;
        prop_assert_eq!(
            prober.receive(&r_digest, respond_at),
            Err(ProbeError::WrongRequest)
        );

        // 6. Late (now >= req.expires_at)
        prop_assert_eq!(
            prober.receive(&honest, req.expires_at),
            Err(ProbeError::Late)
        );

        // 7. BadTime (responded_at < sent_at and responded_at > now)
        let mut r_early = honest.clone();
        r_early.responded_at = sent_at - 1;
        prop_assert_eq!(
            prober.receive(&r_early, respond_at),
            Err(ProbeError::BadTime)
        );
        prop_assert_eq!(
            prober.receive(&honest, sent_at),
            Err(ProbeError::BadTime)
        );

        // 8. BadSignature
        let mut r_sig = honest.clone();
        r_sig.signature[flip_idx] ^= flip_mask;
        prop_assert_eq!(
            prober.receive(&r_sig, respond_at),
            Err(ProbeError::BadSignature)
        );

        // Invariant: none of the refusals mutated in-flight or evidence state.
        prop_assert!(prober.in_flight("target"));
        prop_assert_eq!(prober.in_flight_count(), 1);
        prop_assert!(prober.evidence("target", respond_at).is_none());

        // Honest delivery now succeeds and records Reachable evidence.
        prop_assert_eq!(prober.receive(&honest, respond_at), Ok(()));
        prop_assert!(!prober.in_flight("target"));
        prop_assert_eq!(prober.in_flight_count(), 0);

        let ev = prober.evidence("target", respond_at).unwrap();
        prop_assert_eq!(ev.status, LinkStatus::Reachable);
        prop_assert_eq!(ev.observed_at, respond_at);
        prop_assert_eq!(ev.expires_at, respond_at.saturating_add(ttl));
        prop_assert!(ev.is_fresh(respond_at));
        prop_assert_eq!(ev.remaining_ttl(respond_at), ttl);
        prop_assert!(!ev.is_fresh(ev.expires_at));
        prop_assert_eq!(ev.remaining_ttl(ev.expires_at), 0);
    }

    #[test]
    fn expire_and_observation_use_min_fresh_expiry(
        base_t in 100u64..100_000,
        delta in 1u64..50,
        timeout in 5u64..50,
        ttl in 100u64..500,
        nonce_a in arb_nonce(),
        nonce_b in arb_nonce(),
    ) {
        let prober_key = signing_key(3);
        let peer_a_key = signing_key(4);
        let cfg = ProbeConfig {
            interval: 10,
            jitter: 5,
            timeout,
            ttl,
        };
        let mut prober = Prober::new(
            "hub".to_owned(),
            prober_key.clone(),
            "world".to_owned(),
            cfg,
            peer_map(&[("peer-a", 4), ("peer-b", 5)]),
            base_t,
        )
        .unwrap();

        let req_a = prober.start("peer-a", nonce_a, base_t).unwrap();
        let req_b = prober.start("peer-b", nonce_b, base_t + delta).unwrap();

        // peer-a answers promptly at base_t + 1.
        let answer_t = base_t + 1;
        let resp_a = respond(
            &peer_a_key,
            "peer-a",
            &req_a,
            &prober_key.verifying_key(),
            answer_t,
        )
        .unwrap();
        prop_assert_eq!(prober.receive(&resp_a, answer_t), Ok(()));

        // peer-b times out at req_b.expires_at.
        let expire_t = req_b.expires_at;
        let expired = prober.expire(expire_t);
        prop_assert_eq!(expired, vec!["peer-b".to_owned()]);

        let ev_a = prober.evidence("peer-a", expire_t);
        let ev_b = prober.evidence("peer-b", expire_t).unwrap();
        prop_assert_eq!(ev_b.status, LinkStatus::Unreachable);
        prop_assert_eq!(ev_b.observed_at, req_b.expires_at);
        prop_assert_eq!(ev_b.expires_at, req_b.expires_at.saturating_add(ttl));

        let obs = prober.observation(expire_t).unwrap();
        prop_assert_eq!(obs.observer.as_str(), "hub");
        prop_assert_eq!(obs.scope.as_str(), "world");
        prop_assert_eq!(obs.observed_at, expire_t);
        prop_assert_eq!(obs.links.len(), prober.fresh_evidence_count(expire_t));

        if let Some(a) = ev_a {
            prop_assert_eq!(obs.links.get("peer-a"), Some(&LinkStatus::Reachable));
            prop_assert_eq!(obs.links.get("peer-b"), Some(&LinkStatus::Unreachable));
            prop_assert_eq!(obs.expires_at, a.expires_at.min(ev_b.expires_at));
        } else {
            prop_assert_eq!(obs.links.get("peer-a"), None);
            prop_assert_eq!(obs.links.get("peer-b"), Some(&LinkStatus::Unreachable));
            prop_assert_eq!(obs.expires_at, ev_b.expires_at);
        }

        // Past both expiries, observation is None.
        let after_all = ev_b.expires_at;
        prop_assert_eq!(prober.fresh_evidence_count(after_all), 0);
        prop_assert!(prober.observation(after_all).is_none());
    }

    #[test]
    fn disable_and_enable_rollback_clears_ephemeral_state_preserving_peers(
        start_t in 10u64..10_000,
        resume_t in 10_001u64..50_000,
        nonce_1 in arb_nonce(),
        nonce_2 in arb_nonce(),
        nonce_3 in arb_nonce(),
    ) {
        let prober_key = signing_key(31);
        let peer_a_key = signing_key(32);
        let cfg = ProbeConfig {
            interval: 60,
            jitter: 15,
            timeout: 20,
            ttl: 300,
        };
        let mut prober = Prober::new(
            "node-0".to_owned(),
            prober_key.clone(),
            "alpha".to_owned(),
            cfg,
            peer_map(&[("peer-a", 32), ("peer-b", 33)]),
            start_t,
        )
        .unwrap();

        let req_a = prober.start("peer-a", nonce_1, start_t).unwrap();
        let _req_b = prober.start("peer-b", nonce_2, start_t).unwrap();
        let resp_a = respond(
            &peer_a_key,
            "peer-a",
            &req_a,
            &prober_key.verifying_key(),
            start_t + 1,
        )
        .unwrap();
        prop_assert_eq!(prober.receive(&resp_a, start_t + 1), Ok(()));
        prop_assert_eq!(prober.in_flight_count(), 1);
        prop_assert_eq!(prober.fresh_evidence_count(start_t + 1), 1);

        // Disable clears in_flight and evidence, but preserves configured peers.
        prober.disable();
        prop_assert!(!prober.is_enabled());
        prop_assert_eq!(prober.peer_count(), 2);
        prop_assert_eq!(prober.in_flight_count(), 0);
        prop_assert_eq!(prober.fresh_evidence_count(start_t + 1), 0);
        prop_assert!(prober.due(u64::MAX).is_empty());
        prop_assert!(prober.observation(start_t + 1).is_none());
        prop_assert_eq!(
            prober.start("peer-a", nonce_3, resume_t),
            Err(ProbeError::Disabled)
        );

        // Re-enable schedules all peers at resume_t and allows probing again.
        prober.enable(resume_t);
        prop_assert!(prober.is_enabled());
        prop_assert!(prober.due(resume_t - 1).is_empty());
        prop_assert_eq!(
            prober.due(resume_t),
            vec!["peer-a".to_owned(), "peer-b".to_owned()]
        );

        let req_again = prober.start("peer-a", nonce_3, resume_t).unwrap();
        let resp_again = respond(
            &peer_a_key,
            "peer-a",
            &req_again,
            &prober_key.verifying_key(),
            resume_t + 1,
        )
        .unwrap();
        prop_assert_eq!(prober.receive(&resp_again, resume_t + 1), Ok(()));
        prop_assert_eq!(prober.fresh_evidence_count(resume_t + 1), 1);
    }
}

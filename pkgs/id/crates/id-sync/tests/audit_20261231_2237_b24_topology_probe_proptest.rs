//! Property-based audit tests for `id_sync::federation::slices::b24_topology_probe`.
//!
//! Covers `Prober` configuration validation, signed `ProbeRequest`/`ProbeResponse`
//! round-trips, `respond` rejection paths, `Prober::receive` tamper/timing checks,
//! timeout expiration to `LinkStatus::Unreachable`, `Evidence` TTL boundaries,
//! `RouteObservation` projection, and `disable`/`enable` rollback semantics.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use ed25519_dalek::{SigningKey, VerifyingKey};
use id_sync::federation::slices::b23_routing_state::{LinkStatus, PeerId};
use id_sync::federation::slices::b24_topology_probe::{
    ConfigError, Evidence, Nonce, ProbeConfig, ProbeError, Prober, RespondError, respond,
};
use proptest::prelude::*;

fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn arb_id(prefix: &'static str) -> impl Strategy<Value = String> {
    (0u16..=512).prop_map(move |n| format!("{prefix}-{n}"))
}

fn key_from_seed(seed: [u8; 32]) -> SigningKey {
    SigningKey::from_bytes(&seed)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `Prober::new` rejects self-probing and zero `timeout` or `ttl`.
    #[test]
    fn prober_config_validation_rejects_self_and_zero_durations(
        me_seed in arb_bytes32(),
        peer_seed in arb_bytes32(),
        interval in 0u64..=1_000,
        jitter in 0u64..=1_000,
        positive in 1u64..=1_000,
        now in 0u64..=100_000,
    ) {
        let me_key = key_from_seed(me_seed);
        let peer_key = key_from_seed(peer_seed);

        let mut self_peers: BTreeMap<PeerId, VerifyingKey> = BTreeMap::new();
        self_peers.insert("node-a".to_owned(), me_key.verifying_key());
        let valid_cfg = ProbeConfig {
            interval,
            jitter,
            timeout: positive,
            ttl: positive,
        };
        prop_assert_eq!(
            Prober::new(
                "node-a".to_owned(),
                me_key.clone(),
                "scope-0".to_owned(),
                valid_cfg,
                self_peers,
                now,
            )
            .unwrap_err(),
            ConfigError::SelfProbe
        );

        let mut peers: BTreeMap<PeerId, VerifyingKey> = BTreeMap::new();
        peers.insert("node-b".to_owned(), peer_key.verifying_key());

        let zero_timeout = ProbeConfig {
            interval,
            jitter,
            timeout: 0,
            ttl: positive,
        };
        prop_assert_eq!(
            Prober::new(
                "node-a".to_owned(),
                me_key.clone(),
                "scope-0".to_owned(),
                zero_timeout,
                peers.clone(),
                now,
            )
            .unwrap_err(),
            ConfigError::ZeroDuration
        );

        let zero_ttl = ProbeConfig {
            interval,
            jitter,
            timeout: positive,
            ttl: 0,
        };
        prop_assert_eq!(
            Prober::new(
                "node-a".to_owned(),
                me_key,
                "scope-0".to_owned(),
                zero_ttl,
                peers,
                now,
            )
            .unwrap_err(),
            ConfigError::ZeroDuration
        );
    }

    /// Valid probe start -> `respond` -> `receive` marks the peer `Reachable`,
    /// produces a matching `RouteObservation` before TTL expiry, and expires
    /// cleanly at `observed_at + ttl`.
    #[test]
    fn valid_probe_round_trip_and_evidence_ttl(
        me_seed in arb_bytes32(),
        peer_seed in arb_bytes32(),
        nonce in arb_bytes32(),
        scope in arb_id("world"),
        interval in 10u64..=1_000,
        jitter in 0u64..=500,
        timeout in 2u64..=500,
        ttl in 1u64..=5_000,
        start_at in 100u64..=100_000,
        resp_delta in 0u64..=500,
        recv_extra in 0u64..=500,
    ) {
        let me_key = key_from_seed(me_seed);
        let peer_key = key_from_seed(peer_seed);
        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), peer_key.verifying_key());

        let config = ProbeConfig {
            interval,
            jitter,
            timeout,
            ttl,
        };
        let mut prober = Prober::new(
            "peer-a".to_owned(),
            me_key.clone(),
            scope.clone(),
            config,
            peers,
            start_at,
        )
        .unwrap();

        prop_assert_eq!(prober.due(start_at), vec!["peer-b".to_owned()]);
        let req = prober.start("peer-b", nonce, start_at).unwrap();
        prop_assert!(prober.in_flight("peer-b"));
        prop_assert_eq!(prober.in_flight_count(), 1);
        prop_assert_eq!(prober.start("peer-b", nonce, start_at), Err(ProbeError::InFlight));
        prop_assert_eq!(prober.start("peer-unknown", nonce, start_at), Err(ProbeError::UnknownPeer));

        // Deterministic preimage and digest.
        prop_assert_eq!(req.preimage(), req.preimage());
        prop_assert_eq!(req.digest(), req.digest());

        let max_offset = timeout - 1;
        let resp_at = start_at.saturating_add(resp_delta % (max_offset + 1));
        let remaining_before_timeout = (start_at + max_offset).saturating_sub(resp_at);
        let recv_at = resp_at.saturating_add(recv_extra % (remaining_before_timeout + 1));

        let resp = respond(&peer_key, "peer-b", &req, &me_key.verifying_key(), resp_at).unwrap();
        prop_assert_eq!(prober.receive(&resp, recv_at), Ok(()));
        prop_assert!(!prober.in_flight("peer-b"));
        prop_assert_eq!(prober.in_flight_count(), 0);
        prop_assert_eq!(prober.fresh_evidence_count(recv_at), 1);

        let ev: Evidence = prober.evidence("peer-b", recv_at).unwrap();
        prop_assert_eq!(ev.status, LinkStatus::Reachable);
        prop_assert_eq!(ev.observed_at, recv_at);
        prop_assert_eq!(ev.expires_at, recv_at.saturating_add(ttl));
        prop_assert!(ev.is_fresh(recv_at));
        prop_assert_eq!(ev.remaining_ttl(recv_at), ttl);
        prop_assert!(!ev.is_fresh(ev.expires_at));
        prop_assert_eq!(ev.remaining_ttl(ev.expires_at), 0);

        let obs = prober.observation(recv_at).unwrap();
        prop_assert_eq!(obs.observer, "peer-a");
        prop_assert_eq!(obs.scope, scope);
        prop_assert_eq!(obs.expires_at, ev.expires_at);
        prop_assert_eq!(obs.links.get("peer-b"), Some(&LinkStatus::Reachable));

        // At expiry boundary, evidence and observation disappear.
        prop_assert_eq!(prober.evidence("peer-b", ev.expires_at), None);
        prop_assert_eq!(prober.observation(ev.expires_at), None);
        prop_assert_eq!(prober.fresh_evidence_count(ev.expires_at), 0);
    }

    /// `respond` rejects wrong target, bad signature, and expired requests;
    /// `Prober::receive` rejects wrong prober/scope/nonce/digest/time/late/bad
    /// signature without clearing the in-flight probe.
    #[test]
    fn respond_and_receive_reject_forged_or_stale_messages(
        me_seed in arb_bytes32(),
        peer_seed in arb_bytes32(),
        nonce in arb_bytes32(),
        start_at in 100u64..=100_000,
        timeout in 5u64..=500,
        flip_byte in 0usize..64,
        flip_mask in 1u8..=u8::MAX,
    ) {
        let me_key = key_from_seed(me_seed);
        let peer_key = key_from_seed(peer_seed);
        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), peer_key.verifying_key());

        let config = ProbeConfig {
            interval: 60,
            jitter: 10,
            timeout,
            ttl: 120,
        };
        let mut prober = Prober::new(
            "peer-a".to_owned(),
            me_key.clone(),
            "scope-a".to_owned(),
            config,
            peers,
            start_at,
        )
        .unwrap();

        let req = prober.start("peer-b", nonce, start_at).unwrap();

        // respond rejections: NotForMe, Expired, BadSignature.
        prop_assert_eq!(
            respond(&peer_key, "peer-c", &req, &me_key.verifying_key(), start_at),
            Err(RespondError::NotForMe)
        );
        prop_assert_eq!(
            respond(&peer_key, "peer-b", &req, &me_key.verifying_key(), req.expires_at),
            Err(RespondError::Expired)
        );
        let mut bad_req = req.clone();
        bad_req.signature[flip_byte] ^= flip_mask;
        prop_assert_eq!(
            respond(&peer_key, "peer-b", &bad_req, &me_key.verifying_key(), start_at),
            Err(RespondError::BadSignature)
        );

        let valid_resp = respond(&peer_key, "peer-b", &req, &me_key.verifying_key(), start_at + 1).unwrap();

        let mut wrong_prober = valid_resp.clone();
        wrong_prober.prober = "peer-z".to_owned();
        prop_assert_eq!(prober.receive(&wrong_prober, start_at + 2), Err(ProbeError::WrongProber));

        let mut wrong_scope = valid_resp.clone();
        wrong_scope.scope = "scope-other".to_owned();
        prop_assert_eq!(prober.receive(&wrong_scope, start_at + 2), Err(ProbeError::WrongScope));

        let mut wrong_nonce = valid_resp.clone();
        wrong_nonce.nonce[0] ^= 0xFF;
        prop_assert_eq!(prober.receive(&wrong_nonce, start_at + 2), Err(ProbeError::WrongNonce));

        let mut wrong_digest = valid_resp.clone();
        wrong_digest.request_digest[0] ^= 0xFF;
        prop_assert_eq!(prober.receive(&wrong_digest, start_at + 2), Err(ProbeError::WrongRequest));

        // Late at expires_at.
        prop_assert_eq!(prober.receive(&valid_resp, req.expires_at), Err(ProbeError::Late));

        // BadTime when responded_at > now.
        prop_assert_eq!(prober.receive(&valid_resp, start_at), Err(ProbeError::BadTime));

        // BadSignature.
        let mut bad_sig = valid_resp;
        bad_sig.signature[flip_byte] ^= flip_mask;
        prop_assert_eq!(prober.receive(&bad_sig, start_at + 2), Err(ProbeError::BadSignature));

        // None of the refusals cleared the in-flight probe or recorded evidence.
        prop_assert!(prober.in_flight("peer-b"));
        prop_assert_eq!(prober.fresh_evidence_count(start_at + 2), 0);
    }

    /// `Prober::expire` marks timed-out probes `Unreachable`, and `disable`
    /// drops in-flight and evidence state while preserving configured peers.
    #[test]
    fn expire_marks_unreachable_and_disable_rolls_back(
        me_seed in arb_bytes32(),
        peer_seed in arb_bytes32(),
        nonce in arb_bytes32(),
        start_at in 100u64..=50_000,
        timeout in 1u64..=200,
        ttl in 10u64..=1_000,
    ) {
        let me_key = key_from_seed(me_seed);
        let peer_key = key_from_seed(peer_seed);
        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), peer_key.verifying_key());

        let config = ProbeConfig {
            interval: 30,
            jitter: 5,
            timeout,
            ttl,
        };
        let mut prober = Prober::new(
            "peer-a".to_owned(),
            me_key,
            "scope-x".to_owned(),
            config,
            peers,
            start_at,
        )
        .unwrap();

        let req = prober.start("peer-b", nonce, start_at).unwrap();
        let expired = prober.expire(req.expires_at);
        prop_assert_eq!(expired, vec!["peer-b".to_owned()]);
        prop_assert!(!prober.in_flight("peer-b"));

        let ev = prober.evidence("peer-b", req.expires_at).unwrap();
        prop_assert_eq!(ev.status, LinkStatus::Unreachable);
        prop_assert_eq!(ev.observed_at, req.expires_at);

        prober.disable();
        prop_assert!(!prober.is_enabled());
        prop_assert_eq!(prober.peer_count(), 1);
        prop_assert!(prober.due(req.expires_at + 100).is_empty());
        prop_assert_eq!(prober.evidence("peer-b", req.expires_at), None);
        prop_assert_eq!(
            prober.start("peer-b", nonce, req.expires_at + 1),
            Err(ProbeError::Disabled)
        );

        prober.enable(req.expires_at + 50);
        prop_assert!(prober.is_enabled());
        prop_assert_eq!(prober.due(req.expires_at + 50), vec!["peer-b".to_owned()]);
    }
}

#[test]
fn unsolicited_response_is_rejected() {
    let me_key = key_from_seed([1u8; 32]);
    let peer_key = key_from_seed([2u8; 32]);
    let mut peers = BTreeMap::new();
    peers.insert("peer-b".to_owned(), peer_key.verifying_key());
    let config = ProbeConfig {
        interval: 30,
        jitter: 5,
        timeout: 10,
        ttl: 60,
    };
    let mut prober = Prober::new(
        "peer-a".to_owned(),
        me_key.clone(),
        "scope-1".to_owned(),
        config,
        peers,
        100,
    )
    .unwrap();
    let nonce: Nonce = [3u8; 32];
    let req = prober.start("peer-b", nonce, 100).unwrap();
    let resp = respond(&peer_key, "peer-b", &req, &me_key.verifying_key(), 101).unwrap();
    assert_eq!(prober.receive(&resp, 102), Ok(()));
    // Replaying the same response after completion is unsolicited.
    assert_eq!(prober.receive(&resp, 103), Err(ProbeError::Unsolicited));
}

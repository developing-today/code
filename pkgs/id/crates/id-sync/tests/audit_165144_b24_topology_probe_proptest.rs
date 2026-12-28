#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based tests for `id_sync::federation::slices::b24_topology_probe` (Run 108).
//!
//! Covers `Prober::new` validation precedence, nonce-derived jitter scheduling and TTL
//! arithmetic, `respond` and `Prober::receive` error precedence with no-mutation guarantees,
//! `Prober::expire` timeout handling and `RouteObservation` minimum-expiry projection,
//! `disable`/`enable` rollback invariants, and `u64::MAX` saturation boundaries.

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b23_routing_state::LinkStatus;
use id_sync::federation::slices::b24_topology_probe::{
    ConfigError, Evidence, ProbeConfig, ProbeError, Prober, REQUEST_DOMAIN, RESPONSE_DOMAIN,
    RespondError, respond,
};
use proptest::prelude::*;

fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prober_new_validates_self_probe_before_zero_duration(
        me_seed in arb_bytes32(),
        peer_seed in arb_bytes32(),
        interval in any::<u64>(),
        jitter in any::<u64>(),
        timeout in 0u64..10,
        ttl in 0u64..10,
        now in any::<u64>(),
    ) {
        let me_key = SigningKey::from_bytes(&me_seed);
        let peer_key = SigningKey::from_bytes(&peer_seed);
        let cfg = ProbeConfig {
            interval,
            jitter,
            timeout,
            ttl,
        };

        // SelfProbe takes precedence even when timeout == 0 or ttl == 0
        let mut self_peers = BTreeMap::new();
        self_peers.insert("node-a".to_owned(), me_key.verifying_key());
        self_peers.insert("node-b".to_owned(), peer_key.verifying_key());
        prop_assert_eq!(
            Prober::new("node-a".to_owned(), me_key.clone(), "scope".to_owned(), cfg, self_peers, now)
                .unwrap_err(),
            ConfigError::SelfProbe
        );

        let mut peers = BTreeMap::new();
        peers.insert("node-b".to_owned(), peer_key.verifying_key());
        let res = Prober::new("node-a".to_owned(), me_key, "scope".to_owned(), cfg, peers, now);
        if timeout == 0 || ttl == 0 {
            prop_assert_eq!(res.unwrap_err(), ConfigError::ZeroDuration);
        } else {
            let prober = res.unwrap();
            prop_assert!(prober.is_enabled());
            prop_assert_eq!(prober.peer_count(), 1);
            prop_assert_eq!(prober.in_flight_count(), 0);
            prop_assert_eq!(prober.due(now), vec!["node-b".to_owned()]);
            prop_assert_eq!(prober.observation(now), None);
        }
    }

    #[test]
    fn probe_roundtrip_jitter_schedule_and_evidence_ttl(
        me_seed in arb_bytes32(),
        peer_seed in arb_bytes32(),
        nonce in arb_bytes32(),
        interval in prop_oneof![0u64..1000, (u64::MAX - 10)..=u64::MAX],
        jitter in prop_oneof![0u64..1000, Just(u64::MAX)],
        timeout in 2u64..500,
        ttl in 1u64..500,
        t0 in 0u64..100_000,
        resp_delta in 0u64..500,
        recv_extra in 0u64..500,
    ) {
        let me_key = SigningKey::from_bytes(&me_seed);
        let peer_key = SigningKey::from_bytes(&peer_seed);
        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), peer_key.verifying_key());

        let cfg = ProbeConfig {
            interval,
            jitter,
            timeout,
            ttl,
        };
        let mut prober = Prober::new(
            "peer-a".to_owned(),
            me_key.clone(),
            "scope-main".to_owned(),
            cfg,
            peers,
            t0,
        )
        .unwrap();

        let req = prober.start("peer-b", nonce, t0).unwrap();
        prop_assert!(req.preimage().starts_with(REQUEST_DOMAIN));
        prop_assert_eq!(req.sent_at, t0);
        prop_assert_eq!(req.expires_at, t0.saturating_add(timeout));
        prop_assert!(prober.in_flight("peer-b"));
        prop_assert_eq!(prober.in_flight_count(), 1);
        // While in flight, peer is not due and second start fails with InFlight
        prop_assert!(prober.due(u64::MAX).is_empty());
        prop_assert_eq!(prober.start("peer-b", nonce, t0), Err(ProbeError::InFlight));

        // Bound resp_at <= recv_at < req.expires_at
        let resp_offset = resp_delta % timeout;
        let resp_at = t0 + resp_offset;
        let remaining_before_exp = (timeout - 1) - resp_offset;
        let recv_at = resp_at + (recv_extra % (remaining_before_exp + 1));

        let resp = respond(&peer_key, "peer-b", &req, &me_key.verifying_key(), resp_at).unwrap();
        prop_assert!(resp.preimage().starts_with(RESPONSE_DOMAIN));
        prop_assert_eq!(resp.request_digest, req.digest());

        prop_assert_eq!(prober.receive(&resp, recv_at), Ok(()));
        prop_assert!(!prober.in_flight("peer-b"));
        prop_assert_eq!(prober.in_flight_count(), 0);

        let expected_ev = Evidence {
            status: LinkStatus::Reachable,
            observed_at: recv_at,
            expires_at: recv_at.saturating_add(ttl),
        };
        prop_assert_eq!(prober.evidence("peer-b", recv_at), Some(expected_ev));
        prop_assert!(expected_ev.is_fresh(recv_at));
        prop_assert_eq!(expected_ev.remaining_ttl(recv_at), ttl);
        prop_assert!(!expected_ev.is_fresh(expected_ev.expires_at));
        prop_assert_eq!(expected_ev.remaining_ttl(expected_ev.expires_at), 0);
        prop_assert_eq!(prober.evidence("peer-b", expected_ev.expires_at), None);

        // Verify exact deterministic jitter scheduling
        let mut head = [0u8; 8];
        head.copy_from_slice(&nonce[..8]);
        let expected_jitter = u64::from_be_bytes(head) % jitter.saturating_add(1);
        let expected_due = t0.saturating_add(interval).saturating_add(expected_jitter);
        prop_assert_eq!(prober.due(expected_due), vec!["peer-b".to_owned()]);
        if expected_due > 0 {
            prop_assert!(prober.due(expected_due - 1).is_empty());
        }
    }

    #[test]
    fn respond_and_receive_error_precedence_and_no_mutation_on_refusal(
        me_seed in arb_bytes32(),
        peer_seed in arb_bytes32(),
        nonce in arb_bytes32(),
        sig_flip_idx in 0usize..64,
        sig_flip_mask in 1u8..=u8::MAX,
    ) {
        let me_key = SigningKey::from_bytes(&me_seed);
        let peer_key = SigningKey::from_bytes(&peer_seed);
        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), peer_key.verifying_key());
        let cfg = ProbeConfig {
            interval: 30,
            jitter: 5,
            timeout: 10,
            ttl: 60,
        };
        let mut prober = Prober::new(
            "peer-a".to_owned(),
            me_key.clone(),
            "scope-x".to_owned(),
            cfg,
            peers,
            100,
        )
        .unwrap();

        let req = prober.start("peer-b", nonce, 100).unwrap();

        // respond precedence: NotForMe -> BadSignature -> Expired
        let mut bad_sig_req = req.clone();
        bad_sig_req.signature[sig_flip_idx] ^= sig_flip_mask;
        prop_assert_eq!(
            respond(&peer_key, "wrong-peer", &bad_sig_req, &me_key.verifying_key(), 200),
            Err(RespondError::NotForMe)
        );
        prop_assert_eq!(
            respond(&peer_key, "peer-b", &bad_sig_req, &me_key.verifying_key(), 200),
            Err(RespondError::BadSignature)
        );
        prop_assert_eq!(
            respond(&peer_key, "peer-b", &req, &me_key.verifying_key(), 110),
            Err(RespondError::Expired)
        );

        let valid_resp = respond(&peer_key, "peer-b", &req, &me_key.verifying_key(), 105).unwrap();

        // Unsolicited
        let mut unsolicited = valid_resp.clone();
        unsolicited.responder = "unknown-peer".to_owned();
        prop_assert_eq!(prober.receive(&unsolicited, 106), Err(ProbeError::Unsolicited));

        // WrongProber
        let mut wrong_prober = valid_resp.clone();
        wrong_prober.prober = "other-prober".to_owned();
        prop_assert_eq!(prober.receive(&wrong_prober, 106), Err(ProbeError::WrongProber));

        // WrongScope
        let mut wrong_scope = valid_resp.clone();
        wrong_scope.scope = "other-scope".to_owned();
        prop_assert_eq!(prober.receive(&wrong_scope, 106), Err(ProbeError::WrongScope));

        // WrongNonce
        let mut wrong_nonce = valid_resp.clone();
        wrong_nonce.nonce[0] ^= 1;
        prop_assert_eq!(prober.receive(&wrong_nonce, 106), Err(ProbeError::WrongNonce));

        // WrongRequest
        let mut wrong_req = valid_resp.clone();
        wrong_req.request_digest[0] ^= 1;
        prop_assert_eq!(prober.receive(&wrong_req, 106), Err(ProbeError::WrongRequest));

        // Late (now >= expires_at = 110)
        prop_assert_eq!(prober.receive(&valid_resp, 110), Err(ProbeError::Late));

        // BadTime (responded_at > now)
        prop_assert_eq!(prober.receive(&valid_resp, 104), Err(ProbeError::BadTime));

        // BadSignature
        let mut bad_sig_resp = valid_resp.clone();
        bad_sig_resp.signature[sig_flip_idx] ^= sig_flip_mask;
        prop_assert_eq!(prober.receive(&bad_sig_resp, 106), Err(ProbeError::BadSignature));

        // All refusals must leave state completely unchanged
        prop_assert!(prober.in_flight("peer-b"));
        prop_assert_eq!(prober.in_flight_count(), 1);
        prop_assert_eq!(prober.fresh_evidence_count(106), 0);
        prop_assert_eq!(prober.evidence("peer-b", 106), None);
    }

    #[test]
    fn expire_marks_timed_out_peers_and_observation_tracks_min_expiry(
        me_seed in arb_bytes32(),
        b_seed in arb_bytes32(),
        c_seed in arb_bytes32(),
        nonce_b in arb_bytes32(),
        nonce_c in arb_bytes32(),
        timeout in 5u64..50,
        ttl in 20u64..100,
        stagger in 1u64..4,
    ) {
        // The scenario asserts both peers are still fresh at peer-b's
        // timeout instant, so peer-c's evidence must outlive it.
        prop_assume!(timeout < stagger + ttl);
        let me_key = SigningKey::from_bytes(&me_seed);
        let b_key = SigningKey::from_bytes(&b_seed);
        let c_key = SigningKey::from_bytes(&c_seed);
        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), b_key.verifying_key());
        peers.insert("peer-c".to_owned(), c_key.verifying_key());

        let cfg = ProbeConfig {
            interval: 30,
            jitter: 0,
            timeout,
            ttl,
        };
        let mut prober = Prober::new(
            "peer-a".to_owned(),
            me_key.clone(),
            "scope-obs".to_owned(),
            cfg,
            peers,
            100,
        )
        .unwrap();

        let req_b = prober.start("peer-b", nonce_b, 100).unwrap();
        let req_c = prober.start("peer-c", nonce_c, 100 + stagger).unwrap();

        // Answer peer-c immediately so it is Reachable with expiry (100 + stagger) + ttl
        let resp_c = respond(&c_key, "peer-c", &req_c, &me_key.verifying_key(), 100 + stagger).unwrap();
        prop_assert_eq!(prober.receive(&resp_c, 100 + stagger), Ok(()));

        // Expire peer-b at its exact timeout (100 + timeout)
        let expired = prober.expire(req_b.expires_at);
        prop_assert_eq!(expired, vec!["peer-b".to_owned()]);
        prop_assert!(!prober.in_flight("peer-b"));

        let ev_b = prober.evidence("peer-b", req_b.expires_at).unwrap();
        prop_assert_eq!(ev_b.status, LinkStatus::Unreachable);
        prop_assert_eq!(ev_b.observed_at, req_b.expires_at);
        prop_assert_eq!(ev_b.expires_at, req_b.expires_at + ttl);

        // At req_b.expires_at, both peer-b and peer-c are fresh; min expiry is peer-c's
        let obs = prober.observation(req_b.expires_at).unwrap();
        prop_assert_eq!(obs.observer, "peer-a");
        prop_assert_eq!(obs.scope, "scope-obs");
        prop_assert_eq!(obs.observed_at, req_b.expires_at);
        prop_assert_eq!(obs.links.len(), 2);
        prop_assert_eq!(obs.links.get("peer-b"), Some(&LinkStatus::Unreachable));
        prop_assert_eq!(obs.links.get("peer-c"), Some(&LinkStatus::Reachable));
        let ev_c_exp = (100 + stagger) + ttl;
        prop_assert_eq!(obs.expires_at, ev_b.expires_at.min(ev_c_exp));
        prop_assert_eq!(prober.fresh_evidence_count(req_b.expires_at), 2);

        // Once both expire, observation is None
        let after_all = ev_b.expires_at.max(ev_c_exp);
        prop_assert_eq!(prober.fresh_evidence_count(after_all), 0);
        prop_assert_eq!(prober.observation(after_all), None);
    }

    #[test]
    fn disable_clears_state_and_enable_resets_due_and_u64_max_never_panics(
        me_seed in arb_bytes32(),
        peer_seed in arb_bytes32(),
        nonce in arb_bytes32(),
        resume_at in 1u64..10_000,
    ) {
        let me_key = SigningKey::from_bytes(&me_seed);
        let peer_key = SigningKey::from_bytes(&peer_seed);
        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), peer_key.verifying_key());

        let cfg = ProbeConfig {
            interval: u64::MAX,
            jitter: u64::MAX,
            timeout: 10,
            ttl: 20,
        };
        let mut prober = Prober::new(
            "peer-a".to_owned(),
            me_key.clone(),
            "scope-rb".to_owned(),
            cfg,
            peers,
            100,
        )
        .unwrap();

        let _req = prober.start("peer-b", nonce, 100).unwrap();
        prober.disable();
        prop_assert!(!prober.is_enabled());
        prop_assert_eq!(prober.peer_count(), 1);
        prop_assert_eq!(prober.in_flight_count(), 0);
        prop_assert_eq!(prober.fresh_evidence_count(100), 0);
        prop_assert_eq!(prober.observation(100), None);
        prop_assert!(prober.due(u64::MAX).is_empty());
        prop_assert_eq!(prober.start("peer-b", nonce, 100), Err(ProbeError::Disabled));

        prober.enable(resume_at);
        prop_assert!(prober.is_enabled());
        prop_assert_eq!(prober.due(resume_at), vec!["peer-b".to_owned()]);
        prop_assert!(prober.due(resume_at - 1).is_empty());

        // u64::MAX boundary: saturating arithmetic never panics
        let max_req = prober.start("peer-b", nonce, u64::MAX).unwrap();
        prop_assert_eq!(max_req.expires_at, u64::MAX);
        prop_assert_eq!(
            respond(&peer_key, "peer-b", &max_req, &me_key.verifying_key(), u64::MAX),
            Err(RespondError::Expired)
        );
        prop_assert_eq!(prober.expire(u64::MAX), vec!["peer-b".to_owned()]);
        prop_assert_eq!(prober.in_flight_count(), 0);
    }
}

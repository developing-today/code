//! Property-based tests for `id_sync::federation::slices::b24_topology_probe`.
//!
//! Covers nonce-bound topology probe invariants: signed request/response
//! happy path and `RouteObservation` TTL bounds, `respond` rejection
//! precedence (`NotForMe`, `BadSignature`, `Expired`), tamper refusal
//! without mutating in-flight or evidence state, `expire` unreachable
//! transitions, `disable`/`enable` lifecycle rollback, `Prober::new`
//! config validation, and `u64::MAX` jitter/timeout/TTL saturation.

use std::collections::BTreeMap;

use ed25519_dalek::{SigningKey, VerifyingKey};
use id_sync::federation::slices::b23_routing_state::LinkStatus;
use id_sync::federation::slices::b24_topology_probe::{
    ConfigError, Evidence, ProbeConfig, ProbeError, Prober, RespondError, respond,
};
use proptest::prelude::*;

fn key_for(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn single_peer_prober(
    me_seed: u8,
    peer_seed: u8,
    scope: &str,
    config: ProbeConfig,
    now: u64,
) -> Option<(Prober, VerifyingKey, SigningKey)> {
    let me_key = key_for(me_seed);
    let me_vk = me_key.verifying_key();
    let peer_key = key_for(peer_seed);
    let mut peers = BTreeMap::new();
    peers.insert("peer-b".to_owned(), peer_key.verifying_key());
    let prober = Prober::new(
        "peer-a".to_owned(),
        me_key,
        scope.to_owned(),
        config,
        peers,
        now,
    )
    .ok()?;
    Some((prober, me_vk, peer_key))
}

proptest! {
    #[test]
    fn start_respond_receive_happy_path_and_observation_ttl(
        me_seed in 1_u8..=50,
        peer_seed in 51_u8..=100,
        nonce in any::<[u8; 32]>(),
        sent_at in 0_u64..=1_000_000,
        timeout in 2_u64..=10_000,
        ttl in 1_u64..=50_000,
        interval in 0_u64..=10_000,
        jitter in 0_u64..=5_000,
        resp_frac in 0_u64..=100,
        recv_extra in 0_u64..=100,
    ) {
        let config = ProbeConfig {
            interval,
            jitter,
            timeout,
            ttl,
        };
        let Some((mut prober, me_vk, peer_key)) =
            single_peer_prober(me_seed, peer_seed, "scope-main", config, sent_at)
        else {
            prop_assert!(false, "valid Prober should construct");
            return Ok(());
        };

        prop_assert_eq!(prober.due(sent_at), vec!["peer-b".to_owned()]);
        let Ok(req) = prober.start("peer-b", nonce, sent_at) else {
            prop_assert!(false, "start should succeed");
            return Ok(());
        };
        prop_assert!(prober.in_flight("peer-b"));
        prop_assert_eq!(prober.in_flight_count(), 1);
        prop_assert!(prober.due(sent_at).is_empty());

        let max_offset = timeout - 1;
        let resp_offset = resp_frac % timeout;
        let resp_at = sent_at.saturating_add(resp_offset);
        let recv_offset = resp_offset.saturating_add(recv_extra % (max_offset - resp_offset + 1));
        let recv_at = sent_at.saturating_add(recv_offset);

        let Ok(resp) = respond(&peer_key, "peer-b", &req, &me_vk, resp_at) else {
            prop_assert!(false, "valid respond should succeed");
            return Ok(());
        };
        prop_assert_eq!(prober.receive(&resp, recv_at), Ok(()));
        prop_assert!(!prober.in_flight("peer-b"));
        prop_assert_eq!(prober.in_flight_count(), 0);
        prop_assert_eq!(prober.fresh_evidence_count(recv_at), 1);

        let expected_exp = recv_at.saturating_add(ttl);
        let Some(ev) = prober.evidence("peer-b", recv_at) else {
            prop_assert!(false, "evidence should be fresh at recv_at");
            return Ok(());
        };
        prop_assert_eq!(ev.status, LinkStatus::Reachable);
        prop_assert_eq!(ev.observed_at, recv_at);
        prop_assert_eq!(ev.expires_at, expected_exp);
        prop_assert!(ev.is_fresh(recv_at));
        prop_assert_eq!(ev.remaining_ttl(recv_at), ttl);

        let Some(obs) = prober.observation(recv_at) else {
            prop_assert!(false, "observation should be present");
            return Ok(());
        };
        prop_assert_eq!(obs.observer, "peer-a");
        prop_assert_eq!(obs.scope, "scope-main");
        prop_assert_eq!(obs.expires_at, expected_exp);
        prop_assert_eq!(obs.links.get("peer-b"), Some(&LinkStatus::Reachable));

        // Evidence expires at exact expires_at boundary.
        prop_assert!(prober.evidence("peer-b", expected_exp).is_none());
        prop_assert_eq!(prober.fresh_evidence_count(expected_exp), 0);
        prop_assert!(prober.observation(expected_exp).is_none());
    }

    #[test]
    fn respond_rejects_wrong_target_bad_signature_and_expired_in_order(
        me_seed in 1_u8..=40,
        peer_seed in 41_u8..=80,
        nonce in any::<[u8; 32]>(),
        sig_idx in 0_usize..64,
        bit_mask in 1_u8..=255,
        sent_at in 0_u64..=500_000,
        timeout in 1_u64..=10_000,
        late_extra in 0_u64..=10_000,
    ) {
        let config = ProbeConfig {
            interval: 100,
            jitter: 10,
            timeout,
            ttl: 1_000,
        };
        let Some((mut prober, me_vk, peer_key)) =
            single_peer_prober(me_seed, peer_seed, "scope-r", config, sent_at)
        else {
            prop_assert!(false);
            return Ok(());
        };
        let Ok(req) = prober.start("peer-b", nonce, sent_at) else {
            prop_assert!(false);
            return Ok(());
        };

        // 1. NotForMe precedes signature and expiry checks.
        let mut bad_sig_req = req.clone();
        bad_sig_req.signature[sig_idx] ^= bit_mask;
        prop_assert_eq!(
            respond(&peer_key, "other-peer", &bad_sig_req, &me_vk, req.expires_at),
            Err(RespondError::NotForMe)
        );

        // 2. BadSignature precedes expiry check.
        prop_assert_eq!(
            respond(&peer_key, "peer-b", &bad_sig_req, &me_vk, req.expires_at),
            Err(RespondError::BadSignature)
        );

        // 3. Valid signature but expired at or after expires_at.
        let expired_now = req.expires_at.saturating_add(late_extra);
        prop_assert_eq!(
            respond(&peer_key, "peer-b", &req, &me_vk, expired_now),
            Err(RespondError::Expired)
        );
    }

    #[test]
    fn receive_refuses_tampered_fields_without_mutating_state(
        me_seed in 1_u8..=40,
        peer_seed in 41_u8..=80,
        nonce in any::<[u8; 32]>(),
        sig_idx in 0_usize..64,
        bit_mask in 1_u8..=255,
        sent_at in 100_u64..=500_000,
    ) {
        let config = ProbeConfig {
            interval: 100,
            jitter: 10,
            timeout: 100,
            ttl: 1_000,
        };
        let Some((mut prober, me_vk, peer_key)) =
            single_peer_prober(me_seed, peer_seed, "scope-t", config, sent_at)
        else {
            prop_assert!(false);
            return Ok(());
        };
        let Ok(req) = prober.start("peer-b", nonce, sent_at) else {
            prop_assert!(false);
            return Ok(());
        };
        let resp_at = sent_at + 10;
        let recv_at = sent_at + 20;
        let Ok(valid) = respond(&peer_key, "peer-b", &req, &me_vk, resp_at) else {
            prop_assert!(false);
            return Ok(());
        };

        // Unsolicited responder
        let mut unsolicited = valid.clone();
        unsolicited.responder = "unknown-peer".to_owned();
        prop_assert_eq!(prober.receive(&unsolicited, recv_at), Err(ProbeError::Unsolicited));

        // WrongProber
        let mut wrong_prober = valid.clone();
        wrong_prober.prober = "peer-z".to_owned();
        prop_assert_eq!(prober.receive(&wrong_prober, recv_at), Err(ProbeError::WrongProber));

        // WrongScope
        let mut wrong_scope = valid.clone();
        wrong_scope.scope = "scope-other".to_owned();
        prop_assert_eq!(prober.receive(&wrong_scope, recv_at), Err(ProbeError::WrongScope));

        // WrongNonce
        let mut wrong_nonce = valid.clone();
        wrong_nonce.nonce[0] ^= 0xff;
        prop_assert_eq!(prober.receive(&wrong_nonce, recv_at), Err(ProbeError::WrongNonce));

        // WrongRequest
        let mut wrong_req = valid.clone();
        wrong_req.request_digest[0] ^= 0xff;
        prop_assert_eq!(prober.receive(&wrong_req, recv_at), Err(ProbeError::WrongRequest));

        // Late
        prop_assert_eq!(prober.receive(&valid, req.expires_at), Err(ProbeError::Late));

        // BadTime (responded_at < sent_at and responded_at > now)
        let mut too_early = valid.clone();
        too_early.responded_at = sent_at - 1;
        prop_assert_eq!(prober.receive(&too_early, recv_at), Err(ProbeError::BadTime));
        prop_assert_eq!(prober.receive(&valid, resp_at - 1), Err(ProbeError::BadTime));

        // BadSignature
        let mut bad_sig = valid;
        bad_sig.signature[sig_idx] ^= bit_mask;
        prop_assert_eq!(prober.receive(&bad_sig, recv_at), Err(ProbeError::BadSignature));

        // Refusals never drop in-flight probe or record evidence.
        prop_assert!(prober.in_flight("peer-b"));
        prop_assert!(prober.evidence("peer-b", recv_at).is_none());
    }

    #[test]
    fn expire_marks_late_probes_unreachable_and_clears_inflight(
        me_seed in 1_u8..=40,
        nonce_a in any::<[u8; 32]>(),
        nonce_b in any::<[u8; 32]>(),
        sent_at in 0_u64..=500_000,
        timeout in 1_u64..=10_000,
        ttl in 1_u64..=20_000,
    ) {
        let me_key = key_for(me_seed);
        let mut peers = BTreeMap::new();
        peers.insert("peer-c".to_owned(), key_for(61).verifying_key());
        peers.insert("peer-b".to_owned(), key_for(62).verifying_key());
        let config = ProbeConfig {
            interval: 100,
            jitter: 10,
            timeout,
            ttl,
        };
        let Ok(mut prober) =
            Prober::new("peer-a".to_owned(), me_key, "scope-e".to_owned(), config, peers, sent_at)
        else {
            prop_assert!(false);
            return Ok(());
        };

        prop_assert!(prober.start("peer-c", nonce_a, sent_at).is_ok());
        prop_assert!(prober.start("peer-b", nonce_b, sent_at).is_ok());

        let deadline = sent_at.saturating_add(timeout);
        prop_assert!(prober.expire(deadline - 1).is_empty());
        prop_assert_eq!(prober.in_flight_count(), 2);

        let expired = prober.expire(deadline);
        prop_assert_eq!(expired, vec!["peer-b".to_owned(), "peer-c".to_owned()]);
        prop_assert_eq!(prober.in_flight_count(), 0);

        for peer in ["peer-b", "peer-c"] {
            let Some(ev) = prober.evidence(peer, deadline) else {
                prop_assert!(false, "unreachable evidence should be recorded");
                return Ok(());
            };
            prop_assert_eq!(ev.status, LinkStatus::Unreachable);
            prop_assert_eq!(ev.observed_at, deadline);
            prop_assert_eq!(ev.expires_at, deadline.saturating_add(ttl));
        }
    }

    #[test]
    fn disable_drops_state_and_enable_reschedules_all_peers(
        me_seed in 1_u8..=40,
        peer_seed in 41_u8..=80,
        nonce in any::<[u8; 32]>(),
        t1 in 0_u64..=500_000,
        t2 in 500_001_u64..=1_000_000,
    ) {
        let config = ProbeConfig {
            interval: 50,
            jitter: 10,
            timeout: 20,
            ttl: 1_000,
        };
        let Some((mut prober, _, _)) =
            single_peer_prober(me_seed, peer_seed, "scope-d", config, t1)
        else {
            prop_assert!(false);
            return Ok(());
        };

        prop_assert!(prober.start("peer-b", nonce, t1).is_ok());
        prober.disable();

        prop_assert!(!prober.is_enabled());
        prop_assert_eq!(prober.peer_count(), 1);
        prop_assert_eq!(prober.in_flight_count(), 0);
        prop_assert_eq!(prober.fresh_evidence_count(t1), 0);
        prop_assert!(prober.due(t1).is_empty());
        prop_assert!(prober.observation(t1).is_none());
        prop_assert_eq!(prober.start("peer-b", nonce, t1), Err(ProbeError::Disabled));

        prober.enable(t2);
        prop_assert!(prober.is_enabled());
        prop_assert!(prober.due(t2 - 1).is_empty());
        prop_assert_eq!(prober.due(t2), vec!["peer-b".to_owned()]);
    }

    #[test]
    fn config_validation_and_u64_max_jitter_timeout_boundaries(
        me_seed in 1_u8..=40,
        peer_seed in 41_u8..=80,
        nonce in any::<[u8; 32]>(),
        now in any::<u64>(),
    ) {
        let me_key = key_for(me_seed);
        let mut self_peers = BTreeMap::new();
        self_peers.insert("peer-a".to_owned(), me_key.verifying_key());
        let valid_cfg = ProbeConfig {
            interval: 10,
            jitter: 5,
            timeout: 10,
            ttl: 20,
        };
        prop_assert_eq!(
            Prober::new("peer-a".to_owned(), me_key.clone(), "s".to_owned(), valid_cfg, self_peers, 0).err(),
            Some(ConfigError::SelfProbe)
        );

        let zero_timeout = ProbeConfig { timeout: 0, ..valid_cfg };
        let zero_ttl = ProbeConfig { ttl: 0, ..valid_cfg };
        prop_assert_eq!(
            Prober::new("peer-a".to_owned(), me_key.clone(), "s".to_owned(), zero_timeout, BTreeMap::new(), 0).err(),
            Some(ConfigError::ZeroDuration)
        );
        prop_assert_eq!(
            Prober::new("peer-a".to_owned(), me_key, "s".to_owned(), zero_ttl, BTreeMap::new(), 0).err(),
            Some(ConfigError::ZeroDuration)
        );

        let max_cfg = ProbeConfig {
            interval: u64::MAX,
            jitter: u64::MAX,
            timeout: u64::MAX,
            ttl: u64::MAX,
        };
        let Some((mut prober, _, _)) = single_peer_prober(me_seed, peer_seed, "s", max_cfg, now) else {
            prop_assert!(false);
            return Ok(());
        };
        let Ok(req) = prober.start("peer-b", nonce, now) else {
            prop_assert!(false);
            return Ok(());
        };
        prop_assert_eq!(req.expires_at, u64::MAX);
    }
}

#[test]
fn duplicate_inflight_unknown_peer_and_evidence_helpers() {
    let config = ProbeConfig {
        interval: 60,
        jitter: 10,
        timeout: 30,
        ttl: 120,
    };
    let Some((mut prober, _, _)) = single_peer_prober(11, 22, "scope-u", config, 100) else {
        assert!(false, "valid prober should construct");
        return;
    };

    assert_eq!(
        prober.start("missing", [1; 32], 100),
        Err(ProbeError::UnknownPeer)
    );
    assert!(prober.start("peer-b", [2; 32], 100).is_ok());
    assert_eq!(
        prober.start("peer-b", [3; 32], 101),
        Err(ProbeError::InFlight)
    );

    let ev = Evidence {
        status: LinkStatus::Reachable,
        observed_at: 100,
        expires_at: 220,
    };
    assert!(ev.is_fresh(219));
    assert_eq!(ev.remaining_ttl(219), 1);
    assert!(!ev.is_fresh(220));
    assert_eq!(ev.remaining_ttl(220), 0);
    assert_eq!(ev.remaining_ttl(500), 0);
}

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b23_routing_state::LinkStatus;
use id_sync::federation::slices::b24_topology_probe::{
    ConfigError, ProbeConfig, ProbeError, Prober, REQUEST_DOMAIN, RESPONSE_DOMAIN, RespondError,
    respond,
};
use proptest::prelude::*;

#[test]
fn test_probe_domains_and_config_validation() {
    assert_eq!(REQUEST_DOMAIN, b"id-sync/b24-probe-request/v1");
    assert_eq!(RESPONSE_DOMAIN, b"id-sync/b24-probe-response/v1");

    let key = SigningKey::from_bytes(&[1_u8; 32]);
    let mut self_peers = BTreeMap::new();
    self_peers.insert("node-a".to_owned(), key.verifying_key());
    let valid_cfg = ProbeConfig {
        interval: 30,
        jitter: 5,
        timeout: 10,
        ttl: 60,
    };
    assert_eq!(
        Prober::new(
            "node-a".to_owned(),
            key.clone(),
            "scope-a".to_owned(),
            valid_cfg,
            self_peers,
            100,
        )
        .unwrap_err(),
        ConfigError::SelfProbe
    );

    let zero_timeout = ProbeConfig {
        timeout: 0,
        ..valid_cfg
    };
    assert_eq!(
        Prober::new(
            "node-a".to_owned(),
            key.clone(),
            "scope-a".to_owned(),
            zero_timeout,
            BTreeMap::new(),
            100,
        )
        .unwrap_err(),
        ConfigError::ZeroDuration
    );

    let zero_ttl = ProbeConfig {
        ttl: 0,
        ..valid_cfg
    };
    assert_eq!(
        Prober::new(
            "node-a".to_owned(),
            key,
            "scope-a".to_owned(),
            zero_ttl,
            BTreeMap::new(),
            100,
        )
        .unwrap_err(),
        ConfigError::ZeroDuration
    );
}

proptest! {
    /// A valid start -> respond -> receive cycle marks the peer reachable,
    /// publishes a scoped `RouteObservation`, and expires cleanly at `now + ttl`.
    #[test]
    fn prop_probe_roundtrip_records_reachable_evidence_and_expires(
        prober_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        interval in 1_u64..600,
        jitter in 0_u64..120,
        timeout in 2_u64..120,
        ttl in 1_u64..600,
        t0 in 1_000_u64..1_000_000,
    ) {
        let prober_key = SigningKey::from_bytes(&prober_seed);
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
            prober_key.clone(),
            "scope-main".to_owned(),
            cfg,
            peers,
            t0,
        )
        .unwrap();

        prop_assert_eq!(prober.due(t0), vec!["peer-b".to_owned()]);

        let req = prober.start("peer-b", nonce, t0).unwrap();
        prop_assert!(prober.in_flight("peer-b"));
        prop_assert_eq!(prober.start("peer-b", nonce, t0), Err(ProbeError::InFlight));

        let t_resp = t0 + 1;
        let t_recv = t0 + 1;
        prop_assert_eq!(
            respond(&peer_key, "other-peer", &req, &prober_key.verifying_key(), t_resp),
            Err(RespondError::NotForMe)
        );
        prop_assert_eq!(
            respond(&peer_key, "peer-b", &req, &prober_key.verifying_key(), t0 + timeout),
            Err(RespondError::Expired)
        );

        let resp = respond(&peer_key, "peer-b", &req, &prober_key.verifying_key(), t_resp).unwrap();
        prop_assert_eq!(prober.receive(&resp, t_recv), Ok(()));
        prop_assert!(!prober.in_flight("peer-b"));

        let ev = prober.evidence("peer-b", t_recv).unwrap();
        prop_assert_eq!(ev.status, LinkStatus::Reachable);
        prop_assert_eq!(ev.observed_at, t_recv);
        prop_assert_eq!(ev.expires_at, t_recv + ttl);
        prop_assert!(ev.is_fresh(t_recv));
        prop_assert_eq!(ev.remaining_ttl(t_recv), ttl);
        prop_assert!(!ev.is_fresh(t_recv + ttl));
        prop_assert_eq!(ev.remaining_ttl(t_recv + ttl), 0);

        let obs = prober.observation(t_recv).unwrap();
        prop_assert_eq!(obs.observer, "peer-a");
        prop_assert_eq!(obs.scope, "scope-main");
        prop_assert_eq!(obs.links.get("peer-b"), Some(&LinkStatus::Reachable));
        prop_assert_eq!(prober.observation(t_recv + ttl), None);
    }

    /// Tampering with prober, scope, nonce, request digest, or signature in a
    /// `ProbeResponse` is refused with the exact error and leaves in-flight
    /// state and evidence untouched.
    #[test]
    fn prop_tampered_response_is_refused_without_mutating_state(
        prober_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        sig_byte in 0_usize..64,
        sig_bit in 0_u8..8,
        t0 in 1_000_u64..100_000,
    ) {
        let prober_key = SigningKey::from_bytes(&prober_seed);
        let peer_key = SigningKey::from_bytes(&peer_seed);
        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), peer_key.verifying_key());

        let cfg = ProbeConfig {
            interval: 60,
            jitter: 10,
            timeout: 20,
            ttl: 60,
        };
        let mut prober = Prober::new(
            "peer-a".to_owned(),
            prober_key.clone(),
            "scope-main".to_owned(),
            cfg,
            peers,
            t0,
        )
        .unwrap();
        let req = prober.start("peer-b", nonce, t0).unwrap();
        let valid = respond(&peer_key, "peer-b", &req, &prober_key.verifying_key(), t0 + 1).unwrap();

        let mut wrong_prober = valid.clone();
        wrong_prober.prober = "peer-x".to_owned();
        prop_assert_eq!(prober.receive(&wrong_prober, t0 + 2), Err(ProbeError::WrongProber));

        let mut wrong_scope = valid.clone();
        wrong_scope.scope = "scope-other".to_owned();
        prop_assert_eq!(prober.receive(&wrong_scope, t0 + 2), Err(ProbeError::WrongScope));

        let mut wrong_nonce = valid.clone();
        wrong_nonce.nonce[0] ^= 1;
        prop_assert_eq!(prober.receive(&wrong_nonce, t0 + 2), Err(ProbeError::WrongNonce));

        let mut wrong_req = valid.clone();
        wrong_req.request_digest[0] ^= 1;
        prop_assert_eq!(prober.receive(&wrong_req, t0 + 2), Err(ProbeError::WrongRequest));

        let mut bad_sig = valid;
        bad_sig.signature[sig_byte] ^= 1_u8 << sig_bit;
        prop_assert_eq!(prober.receive(&bad_sig, t0 + 2), Err(ProbeError::BadSignature));

        prop_assert!(prober.in_flight("peer-b"));
        prop_assert_eq!(prober.evidence("peer-b", t0 + 2), None);
    }

    /// Expiring an unanswered probe records `Unreachable` evidence at `expires_at`,
    /// and `disable()` drops all probe-derived state while preserving peer count.
    #[test]
    fn prop_expire_marks_unreachable_and_disable_drops_state(
        prober_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        timeout in 1_u64..120,
        ttl in 1_u64..600,
        t0 in 1_000_u64..100_000,
    ) {
        let prober_key = SigningKey::from_bytes(&prober_seed);
        let peer_key = SigningKey::from_bytes(&peer_seed);
        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), peer_key.verifying_key());

        let cfg = ProbeConfig {
            interval: 60,
            jitter: 5,
            timeout,
            ttl,
        };
        let mut prober = Prober::new(
            "peer-a".to_owned(),
            prober_key,
            "scope-main".to_owned(),
            cfg,
            peers,
            t0,
        )
        .unwrap();
        let _req = prober.start("peer-b", nonce, t0).unwrap();

        prop_assert!(prober.expire(t0 + timeout - 1).is_empty());
        prop_assert_eq!(prober.expire(t0 + timeout), vec!["peer-b".to_owned()]);
        prop_assert!(!prober.in_flight("peer-b"));

        let ev = prober.evidence("peer-b", t0 + timeout).unwrap();
        prop_assert_eq!(ev.status, LinkStatus::Unreachable);
        prop_assert_eq!(ev.observed_at, t0 + timeout);

        prober.disable();
        prop_assert!(!prober.is_enabled());
        prop_assert_eq!(prober.peer_count(), 1);
        prop_assert_eq!(prober.in_flight_count(), 0);
        prop_assert_eq!(prober.fresh_evidence_count(t0 + timeout), 0);
        prop_assert_eq!(prober.start("peer-b", nonce, t0 + timeout), Err(ProbeError::Disabled));
    }
}

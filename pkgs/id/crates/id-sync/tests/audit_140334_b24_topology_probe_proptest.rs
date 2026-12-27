#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based audit suite for `id_sync::federation::slices::b24_topology_probe` (#10265).

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b23_routing_state::LinkStatus;
use id_sync::federation::slices::b24_topology_probe::{
    ConfigError, ProbeConfig, ProbeError, Prober, RespondError, respond,
};
use proptest::prelude::*;

fn peer_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,12}"
}

proptest! {
    #[test]
    fn prober_new_rejects_self_probe_and_zero_durations(
        seed_me in any::<[u8; 32]>(),
        seed_peer in any::<[u8; 32]>(),
        me in peer_strategy(),
        peer in peer_strategy(),
        interval in 0u64..500,
        jitter in 0u64..500,
    ) {
        prop_assume!(me != peer);

        let sk_me = SigningKey::from_bytes(&seed_me);
        let sk_peer = SigningKey::from_bytes(&seed_peer);

        let mut self_peers = BTreeMap::new();
        self_peers.insert(me.clone(), sk_me.verifying_key());
        let valid_cfg = ProbeConfig {
            interval,
            jitter,
            timeout: 10,
            ttl: 60,
        };
        prop_assert_eq!(
            Prober::new(me.clone(), sk_me.clone(), "scope/a".to_owned(), valid_cfg, self_peers, 0)
                .unwrap_err(),
            ConfigError::SelfProbe
        );

        let mut peers = BTreeMap::new();
        peers.insert(peer, sk_peer.verifying_key());
        let zero_timeout = ProbeConfig {
            interval,
            jitter,
            timeout: 0,
            ttl: 60,
        };
        prop_assert_eq!(
            Prober::new(me.clone(), sk_me.clone(), "scope/a".to_owned(), zero_timeout, peers.clone(), 0)
                .unwrap_err(),
            ConfigError::ZeroDuration
        );

        let zero_ttl = ProbeConfig {
            interval,
            jitter,
            timeout: 10,
            ttl: 0,
        };
        prop_assert_eq!(
            Prober::new(me, sk_me, "scope/a".to_owned(), zero_ttl, peers, 0).unwrap_err(),
            ConfigError::ZeroDuration
        );
    }

    #[test]
    fn probe_roundtrip_records_reachable_evidence_and_observation_until_ttl(
        seed_me in any::<[u8; 32]>(),
        seed_peer in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        now in 10u64..5_000,
        timeout in 5u64..100,
        ttl in 10u64..500,
    ) {
        let sk_me = SigningKey::from_bytes(&seed_me);
        let vk_me = sk_me.verifying_key();
        let sk_peer = SigningKey::from_bytes(&seed_peer);

        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), sk_peer.verifying_key());

        let cfg = ProbeConfig {
            interval: 30,
            jitter: 10,
            timeout,
            ttl,
        };
        let mut prober =
            Prober::new("peer-a".to_owned(), sk_me, "scope/net".to_owned(), cfg, peers, now)
                .unwrap();

        prop_assert_eq!(prober.due(now), vec!["peer-b".to_owned()]);
        let req = prober.start("peer-b", nonce, now).unwrap();
        prop_assert_eq!(prober.start("peer-b", nonce, now), Err(ProbeError::InFlight));

        let resp_time = now + 1;
        let resp = respond(&sk_peer, "peer-b", &req, &vk_me, resp_time).unwrap();
        prop_assert_eq!(prober.receive(&resp, resp_time), Ok(()));

        let ev = prober.evidence("peer-b", resp_time).unwrap();
        prop_assert_eq!(ev.status, LinkStatus::Reachable);
        prop_assert!(ev.is_fresh(resp_time));
        prop_assert_eq!(ev.remaining_ttl(resp_time), ttl);
        prop_assert!(prober.evidence("peer-b", resp_time + ttl).is_none());

        let obs = prober.observation(resp_time).unwrap();
        prop_assert_eq!(obs.observer, "peer-a");
        prop_assert_eq!(obs.scope, "scope/net");
        prop_assert_eq!(obs.links.get("peer-b"), Some(&LinkStatus::Reachable));
        prop_assert!(prober.observation(resp_time + ttl).is_none());
    }

    #[test]
    fn respond_and_receive_reject_tampered_wrong_nonce_and_expired(
        seed_me in any::<[u8; 32]>(),
        seed_peer in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        now in 10u64..5_000,
        timeout in 5u64..100,
    ) {
        let sk_me = SigningKey::from_bytes(&seed_me);
        let vk_me = sk_me.verifying_key();
        let sk_peer = SigningKey::from_bytes(&seed_peer);

        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), sk_peer.verifying_key());

        let cfg = ProbeConfig {
            interval: 30,
            jitter: 5,
            timeout,
            ttl: 60,
        };
        let mut prober =
            Prober::new("peer-a".to_owned(), sk_me, "scope/net".to_owned(), cfg, peers, now)
                .unwrap();
        let req = prober.start("peer-b", nonce, now).unwrap();

        prop_assert_eq!(
            respond(&sk_peer, "peer-other", &req, &vk_me, now + 1),
            Err(RespondError::NotForMe)
        );
        prop_assert_eq!(
            respond(&sk_peer, "peer-b", &req, &vk_me, req.expires_at),
            Err(RespondError::Expired)
        );

        let mut bad_req = req.clone();
        bad_req.signature[0] ^= 0x01;
        prop_assert_eq!(
            respond(&sk_peer, "peer-b", &bad_req, &vk_me, now + 1),
            Err(RespondError::BadSignature)
        );

        let resp = respond(&sk_peer, "peer-b", &req, &vk_me, now + 1).unwrap();

        let mut wrong_nonce = resp.clone();
        wrong_nonce.nonce[0] ^= 0xff;
        prop_assert_eq!(prober.receive(&wrong_nonce, now + 1), Err(ProbeError::WrongNonce));

        let mut bad_sig = resp.clone();
        bad_sig.signature[0] ^= 0x01;
        prop_assert_eq!(prober.receive(&bad_sig, now + 1), Err(ProbeError::BadSignature));

        prop_assert_eq!(prober.receive(&resp, req.expires_at), Err(ProbeError::Late));
        prop_assert_eq!(prober.receive(&resp, now + 1), Ok(()));
    }

    #[test]
    fn expire_marks_timed_out_probe_unreachable_and_clears_in_flight(
        seed_me in any::<[u8; 32]>(),
        seed_peer in any::<[u8; 32]>(),
        nonce1 in any::<[u8; 32]>(),
        nonce2 in any::<[u8; 32]>(),
        now in 10u64..5_000,
        timeout in 5u64..100,
        ttl in 10u64..500,
    ) {
        let sk_me = SigningKey::from_bytes(&seed_me);
        let sk_peer = SigningKey::from_bytes(&seed_peer);

        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), sk_peer.verifying_key());

        let cfg = ProbeConfig {
            interval: 30,
            jitter: 5,
            timeout,
            ttl,
        };
        let mut prober =
            Prober::new("peer-a".to_owned(), sk_me, "scope/net".to_owned(), cfg, peers, now)
                .unwrap();
        let req = prober.start("peer-b", nonce1, now).unwrap();

        prop_assert!(prober.expire(req.expires_at - 1).is_empty());
        let expired = prober.expire(req.expires_at);
        prop_assert_eq!(expired, vec!["peer-b".to_owned()]);

        let ev = prober.evidence("peer-b", req.expires_at).unwrap();
        prop_assert_eq!(ev.status, LinkStatus::Unreachable);
        prop_assert!(prober.start("peer-b", nonce2, req.expires_at + 1).is_ok());
    }
}

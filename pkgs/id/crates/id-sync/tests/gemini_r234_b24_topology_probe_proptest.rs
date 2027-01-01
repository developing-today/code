//! Property-based tests for `id_sync::federation::slices::b24_topology_probe`
//! (Run 234, Refs #10265).

use std::collections::BTreeMap;

use ed25519_dalek::{SigningKey, VerifyingKey};
use id_sync::federation::slices::b23_routing_state::LinkStatus;
use id_sync::federation::slices::b24_topology_probe::{
    ConfigError, Evidence, Nonce, ProbeConfig, ProbeError, Prober, REQUEST_DOMAIN,
    RESPONSE_DOMAIN, RespondError, respond,
};
use proptest::prelude::*;

fn make_key(seed: [u8; 32]) -> SigningKey {
    SigningKey::from_bytes(&seed)
}

fn make_prober(
    me_seed: [u8; 32],
    peer_seed: [u8; 32],
    scope: &str,
    config: ProbeConfig,
    now: u64,
) -> Result<(Prober, SigningKey, SigningKey), ConfigError> {
    let me_key = make_key(me_seed);
    let peer_key = make_key(peer_seed);
    let mut peers = BTreeMap::new();
    peers.insert(String::from("peer-b"), peer_key.verifying_key());
    let prober = Prober::new(
        String::from("node-a"),
        me_key.clone(),
        String::from(scope),
        config,
        peers,
        now,
    )?;
    Ok((prober, me_key, peer_key))
}

#[test]
fn domain_prefixes_and_config_rejections() {
    assert_eq!(REQUEST_DOMAIN, b"id-sync/b24-probe-request/v1");
    assert_eq!(RESPONSE_DOMAIN, b"id-sync/b24-probe-response/v1");

    let key = make_key([1u8; 32]);
    let mut self_peers = BTreeMap::new();
    self_peers.insert(String::from("node-a"), key.verifying_key());
    let cfg = ProbeConfig {
        interval: 10,
        jitter: 5,
        timeout: 4,
        ttl: 20,
    };
    assert_eq!(
        Prober::new(
            String::from("node-a"),
            key.clone(),
            String::from("scope-1"),
            cfg,
            self_peers,
            0
        ),
        Err(ConfigError::SelfProbe)
    );

    let zero_timeout = ProbeConfig {
        timeout: 0,
        ..cfg
    };
    assert_eq!(
        Prober::new(
            String::from("node-a"),
            key.clone(),
            String::from("scope-1"),
            zero_timeout,
            BTreeMap::new(),
            0
        ),
        Err(ConfigError::ZeroDuration)
    );

    let zero_ttl = ProbeConfig { ttl: 0, ..cfg };
    assert_eq!(
        Prober::new(
            String::from("node-a"),
            key,
            String::from("scope-1"),
            zero_ttl,
            BTreeMap::new(),
            0
        ),
        Err(ConfigError::ZeroDuration)
    );
}

proptest! {
    #[test]
    fn evidence_freshness_and_remaining_ttl_invariants(
        observed_at in 0u64..=1_000_000,
        ttl in 1u64..=10_000,
        now in 0u64..=1_010_000,
        reachable in any::<bool>(),
    ) {
        let status = if reachable {
            LinkStatus::Reachable
        } else {
            LinkStatus::Unreachable
        };
        let expires_at = observed_at.saturating_add(ttl);
        let ev = Evidence {
            status,
            observed_at,
            expires_at,
        };
        prop_assert_eq!(ev.is_fresh(now), now < expires_at);
        prop_assert_eq!(ev.remaining_ttl(now), expires_at.saturating_sub(now));
        if ev.is_fresh(now) {
            prop_assert!(ev.remaining_ttl(now) > 0);
        } else {
            prop_assert_eq!(ev.remaining_ttl(now), 0);
        }
    }

    #[test]
    fn probe_round_trip_marks_reachable_and_expires_after_ttl(
        me_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<Nonce>(),
        start_at in 0u64..=100_000,
        interval in 1u64..=100,
        jitter in 0u64..=50,
        timeout in 2u64..=100,
        ttl in 1u64..=200,
        reply_offset in 0u64..=100,
    ) {
        let cfg = ProbeConfig {
            interval,
            jitter,
            timeout,
            ttl,
        };
        let created = make_prober(me_seed, peer_seed, "scope-x", cfg, start_at);
        prop_assert!(created.is_ok());
        let (mut prober, me_key, peer_key) = match created {
            Ok(v) => v,
            Err(_) => return Ok(()),
        };

        prop_assert!(prober.is_enabled());
        prop_assert_eq!(prober.peer_count(), 1);
        prop_assert_eq!(prober.in_flight_count(), 0);
        prop_assert_eq!(prober.due(start_at), vec![String::from("peer-b")]);
        prop_assert!(prober.observation(start_at).is_none());

        let req_res = prober.start("peer-b", nonce, start_at);
        prop_assert!(req_res.is_ok());
        let req = match req_res {
            Ok(r) => r,
            Err(_) => return Ok(()),
        };

        prop_assert!(prober.in_flight("peer-b"));
        prop_assert_eq!(prober.in_flight_count(), 1);
        prop_assert!(prober.due(start_at).is_empty());
        prop_assert_eq!(prober.start("peer-b", nonce, start_at), Err(ProbeError::InFlight));
        prop_assert_eq!(prober.start("unknown", nonce, start_at), Err(ProbeError::UnknownPeer));

        let delta = reply_offset % timeout;
        let reply_at = start_at + delta;

        // Wrong target rejected by responder.
        let wrong_target = respond(&peer_key, "other", &req, &me_key.verifying_key(), reply_at);
        prop_assert_eq!(wrong_target, Err(RespondError::NotForMe));

        // Expired request rejected by responder.
        let expired_req = respond(
            &peer_key,
            "peer-b",
            &req,
            &me_key.verifying_key(),
            start_at + timeout,
        );
        prop_assert_eq!(expired_req, Err(RespondError::Expired));

        // Valid response accepted by prober.
        let resp_res = respond(&peer_key, "peer-b", &req, &me_key.verifying_key(), reply_at);
        prop_assert!(resp_res.is_ok());
        let resp = match resp_res {
            Ok(r) => r,
            Err(_) => return Ok(()),
        };

        // Tampered nonce refused without clearing in-flight state.
        let mut bad_nonce = resp.clone();
        bad_nonce.nonce[0] ^= 0xff;
        prop_assert_eq!(prober.receive(&bad_nonce, reply_at), Err(ProbeError::WrongNonce));
        prop_assert!(prober.in_flight("peer-b"));

        // Valid response clears in-flight and records reachable evidence.
        prop_assert_eq!(prober.receive(&resp, reply_at), Ok(()));
        prop_assert!(!prober.in_flight("peer-b"));
        prop_assert_eq!(prober.fresh_evidence_count(reply_at), 1);

        let ev = prober.evidence("peer-b", reply_at);
        prop_assert_eq!(
            ev,
            Some(Evidence {
                status: LinkStatus::Reachable,
                observed_at: reply_at,
                expires_at: reply_at + ttl,
            })
        );

        let obs = prober.observation(reply_at);
        prop_assert!(obs.is_some());
        if let Some(observation) = obs {
            prop_assert_eq!(observation.observer.as_str(), "node-a");
            prop_assert_eq!(observation.scope.as_str(), "scope-x");
            prop_assert_eq!(observation.expires_at, reply_at + ttl);
            prop_assert_eq!(
                observation.links.get("peer-b").copied(),
                Some(LinkStatus::Reachable)
            );
        }

        // Evidence expires at reply_at + ttl.
        prop_assert!(prober.evidence("peer-b", reply_at + ttl).is_none());
        prop_assert!(prober.observation(reply_at + ttl).is_none());
        prop_assert_eq!(prober.fresh_evidence_count(reply_at + ttl), 0);

        // Unsolicited duplicate response refused.
        prop_assert_eq!(prober.receive(&resp, reply_at), Err(ProbeError::Unsolicited));
    }

    #[test]
    fn timeout_marks_unreachable_and_disable_clears_probe_state(
        me_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<Nonce>(),
        start_at in 0u64..=100_000,
        timeout in 1u64..=100,
        ttl in 1u64..=100,
    ) {
        let cfg = ProbeConfig {
            interval: 10,
            jitter: 5,
            timeout,
            ttl,
        };
        let created = make_prober(me_seed, peer_seed, "scope-y", cfg, start_at);
        prop_assert!(created.is_ok());
        let (mut prober, _, _) = match created {
            Ok(v) => v,
            Err(_) => return Ok(()),
        };

        let started = prober.start("peer-b", nonce, start_at);
        prop_assert!(started.is_ok());

        let expired = prober.expire(start_at + timeout);
        prop_assert_eq!(expired, vec![String::from("peer-b")]);
        prop_assert_eq!(prober.in_flight_count(), 0);
        prop_assert_eq!(
            prober.evidence("peer-b", start_at + timeout),
            Some(Evidence {
                status: LinkStatus::Unreachable,
                observed_at: start_at + timeout,
                expires_at: start_at + timeout + ttl,
            })
        );

        prober.disable();
        prop_assert!(!prober.is_enabled());
        prop_assert_eq!(prober.peer_count(), 1);
        prop_assert_eq!(prober.in_flight_count(), 0);
        prop_assert_eq!(prober.fresh_evidence_count(start_at + timeout), 0);
        prop_assert_eq!(
            prober.start("peer-b", nonce, start_at + timeout),
            Err(ProbeError::Disabled)
        );

        prober.enable(start_at + timeout + 1);
        prop_assert!(prober.is_enabled());
        prop_assert_eq!(
            prober.due(start_at + timeout + 1),
            vec![String::from("peer-b")]
        );
        let _: VerifyingKey = make_key(peer_seed).verifying_key();
    }
}

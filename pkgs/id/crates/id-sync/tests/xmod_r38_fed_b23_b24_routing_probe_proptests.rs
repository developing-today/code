//! Run 38 cross-module property-based tests for `federation::slices::b23_routing_state`
//! and `federation::slices::b24_topology_probe` (Refs #4406).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b23_routing_state::{
    LinkStatus, OBSERVATION_DOMAIN, PartialTopology, RouteObservation, changes,
};
use id_sync::federation::slices::b24_topology_probe::{
    ConfigError, ProbeConfig, ProbeError, Prober, RespondError, respond,
};
use proptest::prelude::*;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn arb_link_status() -> impl Strategy<Value = LinkStatus> {
    prop_oneof![Just(LinkStatus::Reachable), Just(LinkStatus::Unreachable)]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `RouteObservation::encode` / `decode` roundtrips canonical observations,
    /// prefixes with `OBSERVATION_DOMAIN`, and rejects trailing bytes, empty
    /// observers, and self-links fail-closed.
    #[test]
    fn b23_route_observation_canonical_encode_decode_and_fail_closed_invariants(
        observer in "[a-z]{1,8}",
        scope in "[a-z0-9_-]{1,12}",
        observed_at in 1u64..100_000,
        ttl in 1u64..10_000,
        peers in prop::collection::btree_map("[a-z]{1,8}", arb_link_status(), 0..6),
        extra_byte in any::<u8>(),
    ) {
        let mut links = peers;
        links.remove(&observer);

        let obs = RouteObservation {
            observer: observer.clone(),
            scope: scope.clone(),
            observed_at,
            expires_at: observed_at + ttl,
            links: links.clone(),
        };
        let encoded = obs.encode();
        prop_assert!(encoded.starts_with(OBSERVATION_DOMAIN));
        prop_assert_eq!(RouteObservation::decode(&encoded), Some(obs.clone()));

        // Trailing bytes must fail closed.
        let mut with_trailing = encoded.clone();
        with_trailing.push(extra_byte);
        prop_assert_eq!(RouteObservation::decode(&with_trailing), None);

        // Truncated payload must fail closed.
        prop_assert_eq!(RouteObservation::decode(&encoded[..encoded.len() - 1]), None);

        // Self-link must fail closed on decode.
        let mut self_links = links;
        self_links.insert(observer.clone(), LinkStatus::Reachable);
        let self_obs = RouteObservation {
            observer,
            scope,
            observed_at,
            expires_at: observed_at + ttl,
            links: self_links,
        };
        prop_assert_eq!(RouteObservation::decode(&self_obs.encode()), None);

        // Empty observer must fail closed on decode.
        let empty_obs = RouteObservation {
            observer: String::new(),
            ..obs
        };
        prop_assert_eq!(RouteObservation::decode(&empty_obs.encode()), None);
    }

    /// `changes(t, t)` is always empty, and adding a reachable link between two
    /// `PartialTopology` snapshots is detected in `links_gained` / `peers_appeared`.
    #[test]
    fn b23_partial_topology_changes_idempotence_and_delta_invariants(
        obs_a in "[a-z]{1,6}",
        peer_b in "[a-z]{1,6}",
    ) {
        prop_assume!(obs_a != peer_b);

        let before = PartialTopology {
            links: BTreeSet::new(),
            down: BTreeSet::new(),
            current_observers: BTreeSet::new(),
            stale_observers: BTreeSet::new(),
            unobserved: BTreeSet::from([peer_b.clone()]),
        };
        prop_assert!(changes(&before, &before).is_empty());

        let after = PartialTopology {
            links: BTreeSet::from([(obs_a.clone(), peer_b.clone())]),
            down: BTreeSet::new(),
            current_observers: BTreeSet::new(),
            stale_observers: BTreeSet::new(),
            unobserved: BTreeSet::new(),
        };
        let delta = changes(&before, &after);
        prop_assert!(!delta.is_empty());
        prop_assert!(delta.links_added.contains(&(obs_a.clone(), peer_b.clone())));
        prop_assert!(delta.appeared.contains(&peer_b));
        prop_assert!(delta.links_lost.is_empty());

        let rev = changes(&after, &before);
        prop_assert!(rev.links_lost.contains(&(obs_a, peer_b)));
    }

    /// `b24::Prober` enforces config validation, executes the signed
    /// `start -> respond -> receive` lifecycle, emits canonical `b23::RouteObservation`
    /// values that roundtrip through `RouteObservation::encode`/`decode`, and
    /// records `LinkStatus::Unreachable` on timeout expiry.
    #[test]
    fn b24_prober_lifecycle_observation_bridge_and_expiry_invariants(
        prober_seed in 1u8..=80,
        responder_seed in 81u8..=160,
        nonce1 in prop::array::uniform32(any::<u8>()),
        nonce2 in prop::array::uniform32(any::<u8>()),
        now in 1_000u64..100_000,
        interval in 10u64..1_000,
        jitter in 0u64..500,
        timeout in 5u64..200,
        ttl in 20u64..2_000,
    ) {
        let prober_sk = signing_key(prober_seed);
        let responder_sk = signing_key(responder_seed);
        let prober_vk = prober_sk.verifying_key();
        let responder_vk = responder_sk.verifying_key();

        let cfg = ProbeConfig {
            interval,
            jitter,
            timeout,
            ttl,
        };

        // Zero timeout/ttl must be rejected with ConfigError::ZeroDuration
        // (production Prober::new checks timeout/ttl, b24:342 — not interval).
        let bad_cfg = ProbeConfig { timeout: 0, ..cfg };
        let peers_single = BTreeMap::from([("peer-b".to_owned(), responder_vk)]);
        prop_assert_eq!(
            Prober::new(
                "peer-a".to_owned(),
                prober_sk.clone(),
                "scope-1".to_owned(),
                bad_cfg,
                peers_single.clone(),
                now,
            )
            .err(),
            Some(ConfigError::ZeroDuration)
        );

        // Self-probe must be rejected with ConfigError::SelfProbe.
        let self_peers = BTreeMap::from([("peer-a".to_owned(), prober_vk)]);
        prop_assert_eq!(
            Prober::new(
                "peer-a".to_owned(),
                prober_sk.clone(),
                "scope-1".to_owned(),
                cfg,
                self_peers,
                now,
            )
            .err(),
            Some(ConfigError::SelfProbe)
        );

        let mut prober = Prober::new(
            "peer-a".to_owned(),
            prober_sk,
            "scope-1".to_owned(),
            cfg,
            peers_single,
            now,
        )
        .expect("valid prober");

        // Disable / enable gates start().
        prober.disable();
        prop_assert_eq!(prober.start("peer-b", nonce1, now), Err(ProbeError::Disabled));
        prober.enable(now);

        prop_assert!(prober.due(now).contains(&"peer-b".to_owned()));
        let req = prober.start("peer-b", nonce1, now).expect("probe starts");
        prop_assert!(prober.in_flight("peer-b"));
        prop_assert_eq!(prober.start("peer-b", nonce2, now), Err(ProbeError::InFlight));

        // Responder checks target peer, expiry, and signature.
        prop_assert_eq!(
            respond(&responder_sk, "peer-c", &req, &prober_vk, now),
            Err(RespondError::NotForMe)
        );
        prop_assert_eq!(
            respond(&responder_sk, "peer-b", &req, &prober_vk, req.expires_at),
            Err(RespondError::Expired)
        );

        let mut bad_req = req.clone();
        bad_req.signature[0] ^= 0xFF;
        prop_assert_eq!(
            respond(&responder_sk, "peer-b", &bad_req, &prober_vk, now),
            Err(RespondError::BadSignature)
        );

        let resp = respond(&responder_sk, "peer-b", &req, &prober_vk, now + 1)
            .expect("valid response");

        // Tampered response signature fails closed.
        let mut bad_resp = resp.clone();
        bad_resp.signature[0] ^= 0x01;
        prop_assert_eq!(prober.receive(&bad_resp, now + 1), Err(ProbeError::BadSignature));

        // Valid response produces Reachable evidence and a canonical B23 observation.
        prop_assert_eq!(prober.receive(&resp, now + 1), Ok(()));
        prop_assert!(!prober.in_flight("peer-b"));

        let ev = prober.evidence("peer-b", now + 1).expect("evidence recorded");
        prop_assert_eq!(ev.status, LinkStatus::Reachable);
        prop_assert_eq!(ev.observed_at, now + 1);
        prop_assert_eq!(ev.expires_at, now + 1 + ttl);

        let obs = prober.observation(now + 1).expect("observation emitted");
        prop_assert_eq!(obs.observer.clone(), "peer-a");
        prop_assert_eq!(obs.scope.clone(), "scope-1");
        prop_assert_eq!(obs.links.get("peer-b"), Some(&LinkStatus::Reachable));
        prop_assert_eq!(RouteObservation::decode(&obs.encode()), Some(obs));

        // After the next interval + jitter, a new probe that times out yields Unreachable.
        let t_next = now + 1 + interval + jitter + 1;
        let _req2 = prober.start("peer-b", nonce2, t_next).expect("second probe starts");
        let expired = prober.expire(t_next + timeout);
        prop_assert_eq!(expired, vec!["peer-b".to_owned()]);
        let ev2 = prober
            .evidence("peer-b", t_next + timeout)
            .expect("unreachable evidence recorded");
        prop_assert_eq!(ev2.status, LinkStatus::Unreachable);
    }
}

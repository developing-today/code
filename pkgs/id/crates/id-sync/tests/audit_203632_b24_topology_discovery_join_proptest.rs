//! Audit property-based tests for `federation::slices::b24_topology_probe`
//! and `discovery_join` (Run 64, `20261224-203632`, Refs #4406, Refs #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_sync::discovery_client::{ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE};
use id_sync::discovery_join::{DIRECT_DISCLOSURE, JoinRoute, route_for};
use id_sync::federation::slices::b23_routing_state::LinkStatus;
use id_sync::federation::slices::b24_topology_probe::{
    ConfigError, ProbeConfig, ProbeError, Prober, RespondError, respond,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn b24_prober_roundtrip_expiry_tamper_and_disable_invariants(
        me_seed in prop::array::uniform32(any::<u8>()),
        peer_seed in prop::array::uniform32(any::<u8>()),
        nonce in prop::array::uniform32(any::<u8>()),
        interval in 10_u64..500,
        jitter in 0_u64..50,
        timeout in 5_u64..200,
        ttl in 10_u64..1_000,
        now in 1_000_u64..100_000,
    ) {
        let me_key = SigningKey::from_bytes(&me_seed);
        let peer_key = SigningKey::from_bytes(&peer_seed);

        let cfg = ProbeConfig {
            interval,
            jitter,
            timeout,
            ttl,
        };

        // Self-probe and zero durations must be rejected.
        let mut self_peers = BTreeMap::new();
        self_peers.insert("node-a".to_owned(), me_key.verifying_key());
        prop_assert_eq!(
            Prober::new("node-a".to_owned(), me_key.clone(), "scope-1".to_owned(), cfg, self_peers, now)
                .unwrap_err(),
            ConfigError::SelfProbe
        );

        let mut peers = BTreeMap::new();
        peers.insert("node-b".to_owned(), peer_key.verifying_key());
        let zero_cfg = ProbeConfig { timeout: 0, ..cfg };
        prop_assert_eq!(
            Prober::new("node-a".to_owned(), me_key.clone(), "scope-1".to_owned(), zero_cfg, peers.clone(), now)
                .unwrap_err(),
            ConfigError::ZeroDuration
        );

        let mut prober =
            Prober::new("node-a".to_owned(), me_key.clone(), "scope-1".to_owned(), cfg, peers, now).unwrap();
        prop_assert!(prober.is_enabled());
        prop_assert_eq!(prober.peer_count(), 1);
        prop_assert_eq!(prober.due(now), vec!["node-b".to_owned()]);

        let req = prober.start("node-b", nonce, now).unwrap();
        prop_assert!(prober.in_flight("node-b"));
        prop_assert_eq!(prober.in_flight_count(), 1);
        prop_assert_eq!(prober.start("node-b", nonce, now), Err(ProbeError::InFlight));

        // Responder refuses wrong target and expired request.
        prop_assert_eq!(
            respond(&peer_key, "node-c", &req, &me_key.verifying_key(), now),
            Err(RespondError::NotForMe)
        );
        prop_assert_eq!(
            respond(&peer_key, "node-b", &req, &me_key.verifying_key(), req.expires_at),
            Err(RespondError::Expired)
        );

        let resp_time = now.saturating_add(1);
        let resp = respond(&peer_key, "node-b", &req, &me_key.verifying_key(), resp_time).unwrap();

        // Tampered nonce must be refused without clearing in-flight probe.
        let mut bad_nonce = resp.clone();
        bad_nonce.nonce[0] ^= 0xFF;
        prop_assert_eq!(prober.receive(&bad_nonce, resp_time), Err(ProbeError::WrongNonce));
        prop_assert!(prober.in_flight("node-b"));

        // Valid response marks peer Reachable and emits a RouteObservation.
        prober.receive(&resp, resp_time).unwrap();
        prop_assert!(!prober.in_flight("node-b"));
        let ev = prober.evidence("node-b", resp_time).unwrap();
        prop_assert_eq!(ev.status, LinkStatus::Reachable);
        prop_assert!(ev.is_fresh(resp_time));
        prop_assert_eq!(ev.remaining_ttl(resp_time), ttl);
        prop_assert_eq!(prober.fresh_evidence_count(resp_time), 1);

        let obs = prober.observation(resp_time).unwrap();
        prop_assert_eq!(obs.observer, "node-a");
        prop_assert_eq!(obs.scope, "scope-1");
        prop_assert_eq!(obs.links.get("node-b"), Some(&LinkStatus::Reachable));

        // Disable clears evidence and in-flight state; enable re-schedules all peers at now.
        prober.disable();
        prop_assert!(!prober.is_enabled());
        prop_assert!(prober.observation(resp_time).is_none());
        prop_assert_eq!(prober.start("node-b", nonce, resp_time), Err(ProbeError::Disabled));
        let resume_at = resp_time.saturating_add(5);
        prober.enable(resume_at);
        prop_assert!(prober.is_enabled());
        prop_assert_eq!(prober.due(resume_at), vec!["node-b".to_owned()]);
    }

    #[test]
    fn discovery_join_route_for_respects_relay_required_and_disclosures(
        relay_required in any::<bool>(),
        relay in prop::option::of("https://relay-[a-z0-9]{1,10}\\.example\\.org"),
    ) {
        let cfg = ClientDiscoveryConfig {
            subscribed_registries: Vec::new(),
            relay_required,
            facts_required: false,
        };
        let result = route_for(&cfg, relay.as_deref());
        match (relay_required, relay) {
            (true, None) => {
                prop_assert!(result.is_err());
            }
            (true, Some(r)) => {
                let route = result.unwrap();
                prop_assert_eq!(&route, &JoinRoute::RelayOnly { relay: r });
                prop_assert!(!route.opens_direct());
                prop_assert_eq!(route.disclosure(), RELAY_REQUIRED_DISCLOSURE);
            }
            (false, r) => {
                let route = result.unwrap();
                prop_assert_eq!(&route, &JoinRoute::DirectAllowed { relay: r });
                prop_assert!(route.opens_direct());
                prop_assert_eq!(route.disclosure(), DIRECT_DISCLOSURE);
            }
        }
    }
}

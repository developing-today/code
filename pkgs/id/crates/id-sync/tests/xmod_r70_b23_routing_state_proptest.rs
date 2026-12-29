//! Property-based audit tests for `id_sync::federation::slices::b23_routing_state`
//! (Run 70, Refs #4406).
//!
//! Covers canonical `RouteObservation::encode`/`decode` roundtrips and
//! malformed/self-link/trailing-byte rejection, B32-gated `RoutingState::ingest`
//! refusal taxonomy, `topology` dynamic vs `Static` mode, `validation_due`,
//! `prune`, and `changes` topology diff invariants.

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b23_routing_state::{
    LinkStatus, OBSERVATION_DOMAIN, Refusal, RouteObservation, RoutingMode, RoutingPolicy,
    RoutingState, changes,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, SignerAuthorization, sign_envelope,
};
use proptest::prelude::*;

fn arb_link_status() -> impl Strategy<Value = LinkStatus> {
    prop_oneof![Just(LinkStatus::Reachable), Just(LinkStatus::Unreachable)]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_route_observation_encode_decode_roundtrip_and_rejections(
        observed_at in 0u64..=10_000u64,
        ttl in 1u64..=5_000u64,
        raw_links in proptest::collection::btree_map("peer-[b-z][0-9]", arb_link_status(), 0..=8),
        trailing in proptest::collection::vec(any::<u8>(), 1..=8),
    ) {
        let obs = RouteObservation {
            observer: "peer-a".to_owned(),
            scope: "scope-main".to_owned(),
            observed_at,
            expires_at: observed_at + ttl,
            links: raw_links,
        };
        prop_assert_eq!(obs.ttl(), ttl);
        prop_assert!(!obs.is_expired(observed_at));
        prop_assert!(obs.is_expired(observed_at + ttl));
        prop_assert_eq!(obs.reachable_count() + obs.unreachable_count(), obs.links.len());

        let encoded = obs.encode();
        prop_assert!(encoded.starts_with(OBSERVATION_DOMAIN));
        prop_assert_eq!(RouteObservation::decode(&encoded), Some(obs.clone()));

        let mut with_trailing = encoded.clone();
        with_trailing.extend_from_slice(&trailing);
        prop_assert_eq!(RouteObservation::decode(&with_trailing), None);

        let mut bad_domain = encoded;
        bad_domain[0] ^= 0xFF;
        prop_assert_eq!(RouteObservation::decode(&bad_domain), None);

        let mut self_links = obs.links;
        self_links.insert("peer-a".to_owned(), LinkStatus::Reachable);
        let self_obs = RouteObservation {
            observer: "peer-a".to_owned(),
            scope: "scope-main".to_owned(),
            observed_at,
            expires_at: observed_at + ttl,
            links: self_links,
        };
        prop_assert_eq!(RouteObservation::decode(&self_obs.encode()), None);
    }

    #[test]
    fn prop_routing_state_ingest_topology_validation_prune_and_changes(
        seed in any::<[u8; 32]>(),
        observed_at in 100u64..=2_000u64,
        ttl in 10u64..=200u64,
        event_id1 in any::<[u8; 32]>(),
        event_id2 in any::<[u8; 32]>(),
    ) {
        prop_assume!(event_id1 != event_id2);
        let signing = SigningKey::from_bytes(&seed);
        let vk = signing.verifying_key().to_bytes();

        let mut scopes = BTreeSet::new();
        scopes.insert("scope-main".to_owned());
        let gate = IngestGate::new(
            vec![SignerAuthorization {
                identity: "peer-a".to_owned(),
                verifying_key: vk,
                scopes,
            }],
            FreshnessWindow {
                max_age: 500,
                max_future_skew: 50,
            },
        );

        let mut configured_peers = BTreeSet::new();
        configured_peers.insert("peer-a".to_owned());
        configured_peers.insert("peer-b".to_owned());
        configured_peers.insert("peer-c".to_owned());

        let mut static_links = BTreeSet::new();
        static_links.insert(("peer-a".to_owned(), "peer-c".to_owned()));

        let policy = RoutingPolicy {
            mode: RoutingMode::Dynamic,
            max_ttl: 300,
            revalidate_after: ttl / 2,
            configured_peers,
            static_links: static_links.clone(),
        };
        let mut state = RoutingState::new("scope-main".to_owned(), gate, policy);
        prop_assert_eq!(state.scope(), "scope-main");
        prop_assert_eq!(state.mode(), RoutingMode::Dynamic);

        let topo0 = state.topology(observed_at);
        prop_assert!(changes(&topo0, &topo0).is_empty());
        prop_assert!(topo0.has_gaps());

        let mut links = BTreeMap::new();
        links.insert("peer-b".to_owned(), LinkStatus::Reachable);
        links.insert("peer-c".to_owned(), LinkStatus::Unreachable);
        let obs = RouteObservation {
            observer: "peer-a".to_owned(),
            scope: "scope-main".to_owned(),
            observed_at,
            expires_at: observed_at + ttl,
            links,
        };
        let env = sign_envelope(
            &signing,
            "peer-a",
            "scope-main",
            &obs.encode(),
            event_id1,
            observed_at,
        );
        prop_assert_eq!(state.ingest(IngressPath::Remote, &env, observed_at), Ok(()));
        prop_assert_eq!(state.held_observation_count(), 1);
        prop_assert_eq!(state.stale_observation_count(observed_at), 0);
        prop_assert_eq!(state.observation("peer-a"), Some(&obs));

        let topo1 = state.topology(observed_at);
        let diff_0_to_1 = changes(&topo0, &topo1);
        prop_assert!(diff_0_to_1.appeared.contains("peer-a"));
        prop_assert!(diff_0_to_1.appeared.contains("peer-b"));
        prop_assert!(diff_0_to_1.links_added.contains(&("peer-a".to_owned(), "peer-b".to_owned())));

        // Conflict at identical observed_at with different links
        let mut alt_links = BTreeMap::new();
        alt_links.insert("peer-b".to_owned(), LinkStatus::Unreachable);
        let conflict_obs = RouteObservation {
            observer: "peer-a".to_owned(),
            scope: "scope-main".to_owned(),
            observed_at,
            expires_at: observed_at + ttl,
            links: alt_links,
        };
        let conflict_env = sign_envelope(
            &signing,
            "peer-a",
            "scope-main",
            &conflict_obs.encode(),
            event_id2,
            observed_at,
        );
        prop_assert_eq!(
            state.ingest(IngressPath::Local, &conflict_env, observed_at),
            Err(Refusal::Conflict)
        );

        // Expiry makes peer-a stale and due for validation; prune drops it
        let expiry = observed_at + ttl;
        prop_assert_eq!(state.stale_observation_count(expiry), 1);
        let topo_stale = state.topology(expiry);
        prop_assert!(topo_stale.stale_observers.contains("peer-a"));
        let diff_stale = changes(&topo1, &topo_stale);
        prop_assert!(diff_stale.went_stale.contains("peer-a"));
        prop_assert!(state.validation_due(expiry).contains("peer-a"));

        // Static mode rollback uses static_links and validates nothing
        state.set_mode(RoutingMode::Static);
        prop_assert_eq!(state.topology(observed_at).links, static_links);
        prop_assert!(state.validation_due(expiry).is_empty());

        prop_assert_eq!(state.prune(expiry), 1);
        prop_assert_eq!(state.held_observation_count(), 0);
    }
}

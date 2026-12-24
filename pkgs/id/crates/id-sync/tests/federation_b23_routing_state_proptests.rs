//! Property-based tests for federation B23 routing-state freshness,
//! observation codec validation, mode switching, pruning, and topology diffs.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "../src/federation/slices/b32_ingest_gate.rs"]
#[allow(dead_code)]
mod b32_ingest_gate;

#[path = "../src/federation/slices/b23_routing_state.rs"]
#[allow(dead_code)]
mod b23_routing_state;

use std::collections::{BTreeMap, BTreeSet};

use b23_routing_state::{
    LinkStatus, OBSERVATION_DOMAIN, Refusal, RouteObservation, RoutingMode, RoutingPolicy,
    RoutingState, changes,
};
use b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, SignerAuthorization, sign_envelope,
};
use ed25519_dalek::SigningKey;
use proptest::prelude::*;

const SCOPE: &str = "routing/public";

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn build_gate() -> IngestGate {
    let signer = |name: &str, seed: u8, scope: &str| SignerAuthorization {
        identity: name.to_owned(),
        verifying_key: key(seed).verifying_key().to_bytes(),
        scopes: BTreeSet::from([scope.to_owned()]),
    };
    IngestGate::new(
        vec![
            signer("alice", 1, SCOPE),
            signer("bob", 2, SCOPE),
            signer("carol", 3, SCOPE),
            signer("dave", 4, "routing/other"),
        ],
        FreshnessWindow {
            max_age: 1000,
            max_future_skew: 5,
        },
    )
}

fn build_policy(mode: RoutingMode, max_ttl: u64, revalidate_after: u64) -> RoutingPolicy {
    RoutingPolicy {
        mode,
        max_ttl,
        revalidate_after,
        configured_peers: ["alice", "bob", "carol", "erin"]
            .into_iter()
            .map(String::from)
            .collect(),
        static_links: BTreeSet::from([("alice".to_owned(), "erin".to_owned())]),
    }
}

fn make_obs(
    observer: &str,
    scope: &str,
    observed_at: u64,
    expires_at: u64,
    links: BTreeMap<String, LinkStatus>,
) -> RouteObservation {
    RouteObservation {
        observer: observer.to_owned(),
        scope: scope.to_owned(),
        observed_at,
        expires_at,
        links,
    }
}

proptest! {
    #[test]
    fn prop_route_observation_encode_decode_roundtrip_and_trailing_rejection(
        observed_at in 1u64..10_000,
        ttl in 1u64..500,
        bob_up in any::<bool>(),
        carol_up in any::<bool>(),
        extra_byte in any::<u8>(),
    ) {
        let mut links = BTreeMap::new();
        links.insert(
            "bob".to_owned(),
            if bob_up { LinkStatus::Reachable } else { LinkStatus::Unreachable },
        );
        links.insert(
            "carol".to_owned(),
            if carol_up { LinkStatus::Reachable } else { LinkStatus::Unreachable },
        );
        let obs = make_obs("alice", SCOPE, observed_at, observed_at + ttl, links);
        let encoded = obs.encode();
        prop_assert!(encoded.starts_with(OBSERVATION_DOMAIN));

        let decoded = RouteObservation::decode(&encoded);
        prop_assert_eq!(decoded, Some(obs));

        let mut with_trailing = encoded.clone();
        with_trailing.push(extra_byte);
        prop_assert_eq!(RouteObservation::decode(&with_trailing), None);

        // Corrupting the domain prefix must fail decoding.
        let mut bad_domain = encoded;
        bad_domain[0] ^= 0xff;
        prop_assert_eq!(RouteObservation::decode(&bad_domain), None);
    }

    #[test]
    fn prop_self_link_and_empty_observer_rejected_by_codec(
        observed_at in 1u64..10_000,
        ttl in 1u64..500,
    ) {
        let mut self_links = BTreeMap::new();
        self_links.insert("alice".to_owned(), LinkStatus::Reachable);
        let self_obs = make_obs("alice", SCOPE, observed_at, observed_at + ttl, self_links);
        prop_assert_eq!(RouteObservation::decode(&self_obs.encode()), None);

        let empty_obs = make_obs("", SCOPE, observed_at, observed_at + ttl, BTreeMap::new());
        prop_assert_eq!(RouteObservation::decode(&empty_obs.encode()), None);
    }

    #[test]
    fn prop_ingest_enforces_ttl_bounds_and_observer_identity(
        now in 100u64..5_000,
        max_ttl in 20u64..200,
        extra_ttl in 1u64..100,
        event_id in any::<[u8; 32]>(),
    ) {
        let mut state = RoutingState::new(
            SCOPE.to_owned(),
            build_gate(),
            build_policy(RoutingMode::Dynamic, max_ttl, max_ttl / 2),
        );

        // 1. TTL exceeding max_ttl is refused with TtlTooLong.
        let too_long = make_obs(
            "alice",
            SCOPE,
            now,
            now + max_ttl + extra_ttl,
            BTreeMap::from([("bob".to_owned(), LinkStatus::Reachable)]),
        );
        let env_long = sign_envelope(&key(1), "alice", SCOPE, &too_long.encode(), event_id, now);
        prop_assert_eq!(
            state.ingest(IngressPath::Remote, &env_long, now),
            Err(Refusal::TtlTooLong)
        );

        // 2. Observer mismatch (signed by bob, claiming observer alice) is refused.
        let mismatched = make_obs(
            "alice",
            SCOPE,
            now,
            now + max_ttl,
            BTreeMap::from([("carol".to_owned(), LinkStatus::Reachable)]),
        );
        let mut event_id_2 = event_id;
        event_id_2[0] ^= 0x01;
        let env_mismatch =
            sign_envelope(&key(2), "bob", SCOPE, &mismatched.encode(), event_id_2, now);
        prop_assert_eq!(
            state.ingest(IngressPath::Remote, &env_mismatch, now),
            Err(Refusal::ObserverMismatch)
        );

        // 3. Valid observation is admitted, reflected in topology, and expires cleanly on prune.
        let valid = make_obs(
            "alice",
            SCOPE,
            now,
            now + max_ttl,
            BTreeMap::from([("bob".to_owned(), LinkStatus::Reachable)]),
        );
        let mut event_id_3 = event_id;
        event_id_3[0] ^= 0x02;
        let env_valid = sign_envelope(&key(1), "alice", SCOPE, &valid.encode(), event_id_3, now);
        prop_assert_eq!(state.ingest(IngressPath::Remote, &env_valid, now), Ok(()));
        prop_assert!(state.observation("alice").is_some());

        let topo_now = state.topology(now);
        prop_assert!(topo_now.current_observers.contains("alice"));
        prop_assert!(topo_now.reachable().contains("bob"));
        prop_assert!(changes(&topo_now, &topo_now).is_empty());

        let due_later = state.validation_due(now + (max_ttl / 2));
        prop_assert!(due_later.contains("alice"));

        let topo_expired = state.topology(now + max_ttl);
        prop_assert!(topo_expired.stale_observers.contains("alice"));
        let diff = changes(&topo_now, &topo_expired);
        prop_assert!(diff.went_stale.contains("alice"));
        prop_assert!(!diff.is_empty());

        let pruned = state.prune(now + max_ttl);
        prop_assert_eq!(pruned, 1);
        prop_assert!(state.observation("alice").is_none());
    }

    #[test]
    fn prop_static_mode_ignores_dynamic_links_and_serves_static_links(
        now in 100u64..5_000,
        event_id in any::<[u8; 32]>(),
    ) {
        let mut state = RoutingState::new(
            SCOPE.to_owned(),
            build_gate(),
            build_policy(RoutingMode::Dynamic, 100, 40),
        );
        let valid = make_obs(
            "alice",
            SCOPE,
            now,
            now + 80,
            BTreeMap::from([("bob".to_owned(), LinkStatus::Reachable)]),
        );
        let env = sign_envelope(&key(1), "alice", SCOPE, &valid.encode(), event_id, now);
        prop_assert_eq!(state.ingest(IngressPath::Local, &env, now), Ok(()));

        state.set_mode(RoutingMode::Static);
        let static_topo = state.topology(now);
        prop_assert!(static_topo.links.contains(&("alice".to_owned(), "erin".to_owned())));
        prop_assert!(!static_topo.links.contains(&("alice".to_owned(), "bob".to_owned())));
    }
}

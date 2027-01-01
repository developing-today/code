//! Property-based audit suite for `id_sync::federation::slices::b23_routing_state`
//! (`Refs #4406`, `Refs #25105`).
//!
//! Covers:
//! - Canonical `RouteObservation::encode()` / `decode()` round-trips,
//!   `OBSERVATION_DOMAIN` framing, `ttl()` / `is_expired()` / link-count
//!   invariants, and fail-closed rejection of truncated, domain-corrupted, or
//!   trailing-garbage payloads (plus panic-free arbitrary-byte decoding).
//! - `RoutingState::ingest()` enforcement of `ObserverMismatch`, `ScopeMismatch`,
//!   `TimeMismatch`, `BadExpiry`, `TtlTooLong`, `Superseded`, and `Conflict`.
//! - `Dynamic` vs `Static` rollback mode (`set_mode`, `mode`), `topology(now)`
//!   observer/gap classification, `validation_due(now)`, and `prune(now)`.
//! - `changes(before, after)` irreflexivity and mirror antisymmetry.

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b23_routing_state::{
    LinkStatus, OBSERVATION_DOMAIN, PartialTopology, PeerId, Refusal, RouteObservation,
    RoutingMode, RoutingPolicy, RoutingState, changes,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, SignerAuthorization, sign_envelope,
};
use proptest::prelude::*;

fn arb_peer() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{0,8}"
}

fn arb_status() -> impl Strategy<Value = LinkStatus> {
    prop_oneof![Just(LinkStatus::Reachable), Just(LinkStatus::Unreachable)]
}

fn arb_topology() -> impl Strategy<Value = PartialTopology> {
    (
        prop::collection::btree_set((arb_peer(), arb_peer()), 0..8),
        prop::collection::btree_set((arb_peer(), arb_peer()), 0..8),
        prop::collection::btree_set(arb_peer(), 0..6),
        prop::collection::btree_set(arb_peer(), 0..6),
        prop::collection::btree_set(arb_peer(), 0..6),
    )
        .prop_map(
            |(links, down, current_observers, stale_observers, unobserved)| PartialTopology {
                links,
                down,
                current_observers,
                stale_observers,
                unobserved,
            },
        )
}

fn make_auth(sk: &SigningKey, identity: &str, scope: &str) -> SignerAuthorization {
    SignerAuthorization {
        identity: identity.to_owned(),
        verifying_key: sk.verifying_key().to_bytes(),
        scopes: BTreeSet::from([scope.to_owned()]),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn route_observation_encode_decode_roundtrip_and_corruption(
        observer in arb_peer(),
        scope in arb_peer(),
        observed_at in 0_u64..100_000_u64,
        ttl in 1_u64..10_000_u64,
        links in prop::collection::btree_map(arb_peer(), arb_status(), 0..8),
    ) {
        let expires_at = observed_at.saturating_add(ttl);
        // The codec deliberately rejects an observer reporting itself.
        // Check a canonical valid map and an explicit invalid variant for
        // every generated observation, even when the generator collides.
        let mut links = links;
        links.remove(&observer);
        let obs = RouteObservation {
            observer,
            scope,
            observed_at,
            expires_at,
            links,
        };

        prop_assert_eq!(obs.ttl(), ttl);
        prop_assert!(!obs.is_expired(observed_at));
        prop_assert!(!obs.is_expired(expires_at - 1));
        prop_assert!(obs.is_expired(expires_at));
        prop_assert_eq!(obs.reachable_count() + obs.unreachable_count(), obs.links.len());

        let encoded = obs.encode();
        prop_assert!(encoded.starts_with(OBSERVATION_DOMAIN));
        prop_assert_eq!(RouteObservation::decode(&encoded), Some(obs.clone()));

        let mut self_link = obs.clone();
        self_link
            .links
            .insert(obs.observer.clone(), LinkStatus::Reachable);
        prop_assert_eq!(RouteObservation::decode(&self_link.encode()), None);

        // Truncation fails closed.
        prop_assert_eq!(RouteObservation::decode(&encoded[..encoded.len() - 1]), None);

        // Trailing garbage fails closed.
        let mut trailed = encoded.clone();
        trailed.push(0xAA);
        prop_assert_eq!(RouteObservation::decode(&trailed), None);

        // Domain corruption fails closed.
        let mut bad_domain = encoded;
        bad_domain[0] ^= 0xFF;
        prop_assert_eq!(RouteObservation::decode(&bad_domain), None);
    }

    #[test]
    fn route_observation_decode_is_panic_free_on_arbitrary_bytes(
        bytes in prop::collection::vec(any::<u8>(), 0..256),
    ) {
        let _ = RouteObservation::decode(&bytes);
    }

    #[test]
    fn routing_state_enforces_validation_supersede_and_conflict(
        seed in prop::array::uniform32(any::<u8>()),
        now in 1_000_u64..50_000_u64,
        max_ttl in 100_u64..2_000_u64,
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let scope = "mesh/a";
        let gate = IngestGate::new(
            vec![make_auth(&sk, "peer-a", scope)],
            FreshnessWindow {
                max_age: 5_000,
                max_future_skew: 60,
            },
        );
        let policy = RoutingPolicy {
            mode: RoutingMode::Dynamic,
            max_ttl,
            revalidate_after: max_ttl / 2,
            configured_peers: BTreeSet::from(["peer-a".to_owned(), "peer-b".to_owned()]),
            static_links: BTreeSet::from([("peer-a".to_owned(), "peer-b".to_owned())]),
        };
        let mut state = RoutingState::new(scope.to_owned(), gate, policy);
        prop_assert_eq!(state.scope(), scope);
        prop_assert_eq!(state.mode(), RoutingMode::Dynamic);

        let mut links1 = BTreeMap::new();
        links1.insert("peer-b".to_owned(), LinkStatus::Reachable);

        // BadExpiry (expires_at <= observed_at)
        let bad_exp = RouteObservation {
            observer: "peer-a".to_owned(),
            scope: scope.to_owned(),
            observed_at: now,
            expires_at: now,
            links: links1.clone(),
        };
        let env_bad_exp = sign_envelope(&sk, "peer-a", scope, &bad_exp.encode(), [1_u8; 32], now);
        prop_assert_eq!(state.ingest(IngressPath::Internal, &env_bad_exp, now), Err(Refusal::BadExpiry));

        // TtlTooLong
        let too_long = RouteObservation {
            observer: "peer-a".to_owned(),
            scope: scope.to_owned(),
            observed_at: now,
            expires_at: now + max_ttl + 1,
            links: links1.clone(),
        };
        let env_long = sign_envelope(&sk, "peer-a", scope, &too_long.encode(), [2_u8; 32], now);
        prop_assert_eq!(state.ingest(IngressPath::Internal, &env_long, now), Err(Refusal::TtlTooLong));

        // ObserverMismatch (links name peer-a, not the observer: a
        // self-link would fail decode as Malformed before this check)
        let wrong_obs = RouteObservation {
            observer: "peer-b".to_owned(),
            scope: scope.to_owned(),
            observed_at: now,
            expires_at: now + max_ttl,
            links: BTreeMap::from([("peer-a".to_owned(), LinkStatus::Reachable)]),
        };
        let env_obs = sign_envelope(&sk, "peer-a", scope, &wrong_obs.encode(), [3_u8; 32], now);
        prop_assert_eq!(state.ingest(IngressPath::Internal, &env_obs, now), Err(Refusal::ObserverMismatch));

        // ScopeMismatch
        let wrong_scope = RouteObservation {
            observer: "peer-a".to_owned(),
            scope: "mesh/other".to_owned(),
            observed_at: now,
            expires_at: now + max_ttl,
            links: links1.clone(),
        };
        let env_scope = sign_envelope(&sk, "peer-a", scope, &wrong_scope.encode(), [4_u8; 32], now);
        prop_assert_eq!(state.ingest(IngressPath::Internal, &env_scope, now), Err(Refusal::ScopeMismatch));

        // TimeMismatch
        let wrong_time = RouteObservation {
            observer: "peer-a".to_owned(),
            scope: scope.to_owned(),
            observed_at: now - 1,
            expires_at: now + max_ttl - 1,
            links: links1.clone(),
        };
        let env_time = sign_envelope(&sk, "peer-a", scope, &wrong_time.encode(), [5_u8; 32], now);
        prop_assert_eq!(state.ingest(IngressPath::Internal, &env_time, now), Err(Refusal::TimeMismatch));

        // Valid observation succeeds
        let good = RouteObservation {
            observer: "peer-a".to_owned(),
            scope: scope.to_owned(),
            observed_at: now,
            expires_at: now + max_ttl,
            links: links1,
        };
        let env_good = sign_envelope(&sk, "peer-a", scope, &good.encode(), [6_u8; 32], now);
        prop_assert_eq!(state.ingest(IngressPath::Internal, &env_good, now), Ok(()));
        prop_assert_eq!(state.held_observation_count(), 1);
        prop_assert_eq!(state.observation("peer-a"), Some(&good));

        // Same timestamp, different links -> Conflict
        let mut links2 = BTreeMap::new();
        links2.insert("peer-b".to_owned(), LinkStatus::Unreachable);
        let conflict = RouteObservation {
            observer: "peer-a".to_owned(),
            scope: scope.to_owned(),
            observed_at: now,
            expires_at: now + max_ttl,
            links: links2,
        };
        let env_conf = sign_envelope(&sk, "peer-a", scope, &conflict.encode(), [7_u8; 32], now);
        prop_assert_eq!(state.ingest(IngressPath::Internal, &env_conf, now), Err(Refusal::Conflict));

        // Older observation -> Superseded
        let older = RouteObservation {
            observer: "peer-a".to_owned(),
            scope: scope.to_owned(),
            observed_at: now - 1,
            expires_at: now + max_ttl - 1,
            links: BTreeMap::new(),
        };
        let env_old = sign_envelope(&sk, "peer-a", scope, &older.encode(), [8_u8; 32], now - 1);
        prop_assert_eq!(state.ingest(IngressPath::Internal, &env_old, now), Err(Refusal::Superseded));
    }

    #[test]
    fn routing_state_topology_static_mode_validation_due_and_prune(
        seed in prop::array::uniform32(any::<u8>()),
        now in 1_000_u64..10_000_u64,
        ttl in 100_u64..1_000_u64,
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let scope = "mesh/topo";
        let revalidate_after = ttl / 2;
        let gate = IngestGate::new(
            vec![make_auth(&sk, "peer-a", scope)],
            FreshnessWindow {
                max_age: 5_000,
                max_future_skew: 60,
            },
        );
        let static_link = ("peer-a".to_owned(), "peer-c".to_owned());
        let policy = RoutingPolicy {
            mode: RoutingMode::Dynamic,
            max_ttl: ttl,
            revalidate_after,
            configured_peers: BTreeSet::from(["peer-a".to_owned(), "peer-b".to_owned(), "peer-c".to_owned()]),
            static_links: BTreeSet::from([static_link.clone()]),
        };
        let mut state = RoutingState::new(scope.to_owned(), gate, policy);

        let mut links = BTreeMap::new();
        links.insert("peer-b".to_owned(), LinkStatus::Reachable);
        let obs = RouteObservation {
            observer: "peer-a".to_owned(),
            scope: scope.to_owned(),
            observed_at: now,
            expires_at: now + ttl,
            links,
        };
        let env = sign_envelope(&sk, "peer-a", scope, &obs.encode(), [9_u8; 32], now);
        prop_assert_eq!(state.ingest(IngressPath::Internal, &env, now), Ok(()));

        // Fresh dynamic topology: peer-a current; peer-b is mentioned by
        // peer-a's statement (not unobserved); peer-c is configured but
        // mentioned nowhere -> unobserved, so has_gaps == true.
        let topo = state.topology(now);
        prop_assert!(topo.current_observers.contains("peer-a"));
        prop_assert!(!topo.unobserved.contains("peer-b"));
        prop_assert!(topo.unobserved.contains("peer-c"));
        prop_assert!(topo.has_gaps());
        prop_assert!(topo.reachable().contains("peer-b"));
        prop_assert_eq!(state.stale_observation_count(now), 0);

        // Validation due once revalidate_after elapses.
        let due_later = state.validation_due(now + revalidate_after);
        prop_assert!(due_later.contains("peer-a"));

        // Static rollback mode serves static_links exclusively.
        state.set_mode(RoutingMode::Static);
        prop_assert_eq!(state.mode(), RoutingMode::Static);
        let static_topo = state.topology(now);
        prop_assert_eq!(static_topo.links, BTreeSet::from([static_link]));

        // Prune at expiry removes the expired observation.
        state.set_mode(RoutingMode::Dynamic);
        prop_assert_eq!(state.stale_observation_count(now + ttl), 1);
        prop_assert_eq!(state.prune(now + ttl), 1);
        prop_assert_eq!(state.held_observation_count(), 0);
    }

    #[test]
    fn topology_changes_is_irreflexive_and_antisymmetric(
        a in arb_topology(),
        b in arb_topology(),
    ) {
        prop_assert!(changes(&a, &a).is_empty());

        let ab = changes(&a, &b);
        let ba = changes(&b, &a);
        prop_assert_eq!(&ab.links_added, &ba.links_lost);
        prop_assert_eq!(&ab.links_lost, &ba.links_added);
        // vanished split into reported-down (vanished) and simply
        // unspoken-for (lost_sight); antisymmetry holds over the union.
        let ab_gone: BTreeSet<&PeerId> = ab.vanished.iter().chain(&ab.lost_sight).collect();
        let ba_gone: BTreeSet<&PeerId> = ba.vanished.iter().chain(&ba.lost_sight).collect();
        prop_assert_eq!(ab.appeared.iter().collect::<BTreeSet<_>>(), ba_gone);
        prop_assert_eq!(ab_gone, ba.appeared.iter().collect::<BTreeSet<_>>());
    }
}

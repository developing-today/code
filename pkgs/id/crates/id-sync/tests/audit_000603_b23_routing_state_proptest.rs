//! Property-based audit suite for `id-sync` slice B23 (`b23_routing_state`).
//!
//! Covers `RouteObservation` canonical wire round-trips, expiry/TTL boundary
//! saturation, `RoutingState` ingest validation, dynamic vs static topology
//! views, stale observation pruning, and `TopologyChange` diff invariants
//! (Refs #10251).

#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../src/federation/slices/b32_ingest_gate.rs"]
#[allow(dead_code)]
mod b32_ingest_gate;

#[path = "../src/federation/slices/b23_routing_state.rs"]
mod b23_routing_state;

use std::collections::{BTreeMap, BTreeSet};

use b23_routing_state::{
    LinkStatus, Refusal, RouteObservation, RoutingMode, RoutingPolicy, RoutingState, changes,
};
use b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, SignerAuthorization, sign_envelope,
};
use ed25519_dalek::SigningKey;
use proptest::prelude::*;

const SCOPE: &str = "routing/public";

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn make_gate() -> IngestGate {
    let mk = |name: &str, seed: u8, scope: &str| SignerAuthorization {
        identity: name.to_string(),
        verifying_key: signing_key(seed).verifying_key().to_bytes(),
        scopes: BTreeSet::from([scope.to_string()]),
    };
    IngestGate::new(
        vec![
            mk("alice", 1, SCOPE),
            mk("bob", 2, SCOPE),
            mk("carol", 3, SCOPE),
        ],
        FreshnessWindow {
            max_age: 10_000,
            max_future_skew: 60,
        },
    )
}

fn make_policy(max_ttl: u64, revalidate_after: u64) -> RoutingPolicy {
    RoutingPolicy {
        mode: RoutingMode::Dynamic,
        max_ttl,
        revalidate_after,
        configured_peers: BTreeSet::from([
            "alice".to_string(),
            "bob".to_string(),
            "carol".to_string(),
        ]),
        static_links: BTreeSet::from([("alice".to_string(), "bob".to_string())]),
    }
}

fn arb_links() -> impl Strategy<Value = BTreeMap<String, LinkStatus>> {
    prop::collection::btree_map(
        prop_oneof![
            Just("bob".to_string()),
            Just("carol".to_string()),
            Just("dave".to_string())
        ],
        prop_oneof![Just(LinkStatus::Reachable), Just(LinkStatus::Unreachable)],
        0..4,
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn route_observation_encode_decode_roundtrip_and_counts(
        observed_at in prop_oneof![Just(0_u64), Just(u64::MAX), any::<u64>()],
        expires_at in prop_oneof![Just(0_u64), Just(u64::MAX), any::<u64>()],
        now in prop_oneof![Just(0_u64), Just(u64::MAX), any::<u64>()],
        links in arb_links(),
    ) {
        let obs = RouteObservation {
            observer: "alice".to_string(),
            scope: SCOPE.to_string(),
            observed_at,
            expires_at,
            links,
        };

        let encoded = obs.encode();
        let decoded = RouteObservation::decode(&encoded).unwrap();
        prop_assert_eq!(&decoded, &obs);

        prop_assert_eq!(obs.is_expired(now), now >= expires_at);
        prop_assert_eq!(obs.ttl(), expires_at.saturating_sub(observed_at));
        prop_assert_eq!(obs.reachable_count() + obs.unreachable_count(), obs.links.len());
    }

    #[test]
    fn route_observation_decode_never_panics_on_arbitrary_bytes(
        raw in prop::collection::vec(any::<u8>(), 0..96)
    ) {
        let _ = RouteObservation::decode(&raw);
    }

    #[test]
    fn ingest_enforces_observer_scope_time_and_ttl_bounds(
        now in 1_000_u64..5_000,
        max_ttl in 50_u64..500,
        ttl_excess in 1_u64..200,
    ) {
        let mut state = RoutingState::new(SCOPE.to_string(), make_gate(), make_policy(max_ttl, 30));
        prop_assert_eq!(state.scope(), SCOPE);
        prop_assert_eq!(state.mode(), RoutingMode::Dynamic);

        // Observer mismatch (signed by alice, claims bob).
        let wrong_obs = RouteObservation {
            observer: "bob".to_string(),
            scope: SCOPE.to_string(),
            observed_at: now,
            expires_at: now + 10,
            links: BTreeMap::new(),
        };
        let env1 = sign_envelope(&signing_key(1), "alice", SCOPE, &wrong_obs.encode(), [1; 32], now);
        prop_assert_eq!(
            state.ingest(IngressPath::Remote, &env1, now),
            Err(Refusal::ObserverMismatch)
        );

        // BadExpiry (expires_at <= observed_at).
        let bad_exp = RouteObservation {
            observer: "alice".to_string(),
            scope: SCOPE.to_string(),
            observed_at: now,
            expires_at: now,
            links: BTreeMap::new(),
        };
        let env2 = sign_envelope(&signing_key(1), "alice", SCOPE, &bad_exp.encode(), [2; 32], now);
        prop_assert_eq!(
            state.ingest(IngressPath::Remote, &env2, now),
            Err(Refusal::BadExpiry)
        );

        // TtlTooLong (expires_at - observed_at > max_ttl).
        let long_ttl = RouteObservation {
            observer: "alice".to_string(),
            scope: SCOPE.to_string(),
            observed_at: now,
            expires_at: now + max_ttl + ttl_excess,
            links: BTreeMap::new(),
        };
        let env3 = sign_envelope(&signing_key(1), "alice", SCOPE, &long_ttl.encode(), [3; 32], now);
        prop_assert_eq!(
            state.ingest(IngressPath::Remote, &env3, now),
            Err(Refusal::TtlTooLong)
        );

        // TimeMismatch (observed_at != envelope issued_at).
        let wrong_time = RouteObservation {
            observer: "alice".to_string(),
            scope: SCOPE.to_string(),
            observed_at: now + 1,
            expires_at: now + 20,
            links: BTreeMap::new(),
        };
        let env4 = sign_envelope(&signing_key(1), "alice", SCOPE, &wrong_time.encode(), [4; 32], now);
        prop_assert_eq!(
            state.ingest(IngressPath::Remote, &env4, now),
            Err(Refusal::TimeMismatch)
        );

        prop_assert_eq!(state.held_observation_count(), 0);
    }

    #[test]
    fn topology_lifecycle_pruning_static_mode_and_changes(
        now in 1_000_u64..5_000,
        ttl in 60_u64..300,
        links in arb_links(),
    ) {
        let mut state = RoutingState::new(SCOPE.to_string(), make_gate(), make_policy(600, 30));
        let before = state.topology(now);
        prop_assert!(before.has_gaps());
        prop_assert!(changes(&before, &before).is_empty());

        let obs = RouteObservation {
            observer: "alice".to_string(),
            scope: SCOPE.to_string(),
            observed_at: now,
            expires_at: now + ttl,
            links: links.clone(),
        };
        let env = sign_envelope(&signing_key(1), "alice", SCOPE, &obs.encode(), [10; 32], now);
        state.ingest(IngressPath::Remote, &env, now).unwrap();

        prop_assert_eq!(state.held_observation_count(), 1);
        prop_assert_eq!(state.stale_observation_count(now), 0);
        prop_assert_eq!(state.observation("alice"), Some(&obs));

        let mid = state.topology(now);
        prop_assert!(mid.current_observers.contains("alice"));
        prop_assert_eq!(mid.links.len(), obs.reachable_count());
        prop_assert_eq!(mid.down.len(), obs.unreachable_count());

        let diff_add = changes(&before, &mid);
        prop_assert_eq!(diff_add.links_added.len(), obs.reachable_count());
        prop_assert!(diff_add.links_lost.is_empty());

        // At expiry, observation becomes stale and is pruned cleanly.
        let exp_time = now + ttl;
        prop_assert_eq!(state.stale_observation_count(exp_time), 1);
        let expired_topo = state.topology(exp_time);
        prop_assert!(expired_topo.stale_observers.contains("alice"));
        prop_assert!(state.validation_due(exp_time).contains("alice"));

        let diff_exp = changes(&mid, &expired_topo);
        prop_assert!(diff_exp.went_stale.contains("alice"));
        prop_assert_eq!(diff_exp.links_lost.len(), obs.reachable_count());

        let pruned = state.prune(exp_time);
        prop_assert_eq!(pruned, 1);
        prop_assert_eq!(state.held_observation_count(), 0);

        // Static mode exposes configured static_links regardless of dynamic observations.
        state.set_mode(RoutingMode::Static);
        prop_assert_eq!(state.mode(), RoutingMode::Static);
        let static_topo = state.topology(exp_time);
        prop_assert!(static_topo.links.contains(&("alice".to_string(), "bob".to_string())));
        prop_assert!(static_topo.reachable().contains("bob"));
    }
}

//! Property-based invariants for `federation::slices::b23_routing_state`.
//!
//! Covers canonical `RouteObservation` encode/decode round-trips, wire
//! rejection of malformed/trailing/self-link payloads, `RoutingState::ingest`
//! refusal paths, staleness and expiry transitions, periodic validation
//! scheduling, static rollback mode, pruning, and `changes` topology diffs.

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b23_routing_state::{
    LinkStatus, PartialTopology, Refusal, RouteObservation, RoutingMode, RoutingPolicy,
    RoutingState, changes,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, SignerAuthorization, sign_envelope,
};
use proptest::prelude::*;

fn make_gate(signer: &str, vk: [u8; 32], scope: &str) -> IngestGate {
    let mut scopes = BTreeSet::new();
    scopes.insert(scope.to_owned());
    IngestGate::new(
        vec![SignerAuthorization {
            identity: signer.to_owned(),
            verifying_key: vk,
            scopes,
        }],
        FreshnessWindow {
            max_age: 1_000,
            max_future_skew: 100,
        },
    )
}

proptest! {
    #[test]
    fn route_observation_round_trip_and_helpers(
        observed_at in 1u64..100_000,
        ttl in 1u64..10_000,
        b_up in any::<bool>(),
        c_up in any::<bool>(),
        d_present in any::<bool>(),
    ) {
        let expires_at = observed_at.saturating_add(ttl);
        let mut links = BTreeMap::new();
        links.insert(
            "peer-b".to_owned(),
            if b_up { LinkStatus::Reachable } else { LinkStatus::Unreachable },
        );
        links.insert(
            "peer-c".to_owned(),
            if c_up { LinkStatus::Reachable } else { LinkStatus::Unreachable },
        );
        if d_present {
            links.insert("peer-d".to_owned(), LinkStatus::Reachable);
        }

        let obs = RouteObservation {
            observer: "peer-a".to_owned(),
            scope: "scope-main".to_owned(),
            observed_at,
            expires_at,
            links,
        };

        prop_assert_eq!(obs.ttl(), ttl);
        prop_assert!(!obs.is_expired(expires_at.saturating_sub(1)));
        prop_assert!(obs.is_expired(expires_at));
        prop_assert_eq!(obs.reachable_count() + obs.unreachable_count(), obs.links.len());

        let bytes = obs.encode();
        prop_assert_eq!(RouteObservation::decode(&bytes), Some(obs.clone()));

        let mut trailing = bytes.clone();
        trailing.push(1);
        prop_assert_eq!(RouteObservation::decode(&trailing), None);

        let truncated = &bytes[..bytes.len().saturating_sub(1)];
        prop_assert_eq!(RouteObservation::decode(truncated), None);

        let mut bad_domain = bytes;
        bad_domain[0] ^= 0xFF;
        prop_assert_eq!(RouteObservation::decode(&bad_domain), None);

        let mut self_obs = obs;
        self_obs.links.insert("peer-a".to_owned(), LinkStatus::Reachable);
        prop_assert_eq!(RouteObservation::decode(&self_obs.encode()), None);
    }

    #[test]
    fn routing_state_ingest_staleness_validation_prune_and_static_mode(
        seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        t0 in 100u64..10_000,
        ttl in 30u64..200,
        reval in 5u64..20,
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let vk = sk.verifying_key().to_bytes();
        let scope = "scope-main";
        let gate = make_gate("peer-a", vk, scope);

        let mut configured_peers = BTreeSet::new();
        configured_peers.insert("peer-a".to_owned());
        configured_peers.insert("peer-b".to_owned());
        configured_peers.insert("peer-c".to_owned());

        let mut static_links = BTreeSet::new();
        static_links.insert(("peer-a".to_owned(), "peer-c".to_owned()));

        let policy = RoutingPolicy {
            mode: RoutingMode::Dynamic,
            max_ttl: 300,
            revalidate_after: reval,
            configured_peers,
            static_links: static_links.clone(),
        };

        let mut state = RoutingState::new(scope.to_owned(), gate, policy);
        prop_assert_eq!(state.mode(), RoutingMode::Dynamic);
        prop_assert_eq!(state.scope(), scope);
        prop_assert_eq!(state.held_observation_count(), 0);

        let mut links = BTreeMap::new();
        links.insert("peer-b".to_owned(), LinkStatus::Reachable);
        links.insert("peer-c".to_owned(), LinkStatus::Unreachable);
        let obs = RouteObservation {
            observer: "peer-a".to_owned(),
            scope: scope.to_owned(),
            observed_at: t0,
            expires_at: t0.saturating_add(ttl),
            links,
        };

        let env = sign_envelope(&sk, "peer-a", scope, &obs.encode(), event_id, t0);
        prop_assert_eq!(state.ingest(IngressPath::Remote, &env, t0), Ok(()));
        prop_assert_eq!(state.held_observation_count(), 1);
        prop_assert_eq!(state.stale_observation_count(t0), 0);
        prop_assert_eq!(state.observation("peer-a"), Some(&obs));

        let topo_fresh = state.topology(t0);
        prop_assert!(topo_fresh.current_observers.contains("peer-a"));
        prop_assert!(topo_fresh.links.contains(&("peer-a".to_owned(), "peer-b".to_owned())));
        prop_assert!(topo_fresh.down.contains(&("peer-a".to_owned(), "peer-c".to_owned())));
        prop_assert!(topo_fresh.unobserved.is_empty());
        prop_assert!(!topo_fresh.has_gaps());
        prop_assert!(changes(&topo_fresh, &topo_fresh).is_empty());

        let due_now = state.validation_due(t0);
        prop_assert!(!due_now.contains("peer-a"));
        prop_assert!(due_now.contains("peer-b"));

        let due_later = state.validation_due(t0.saturating_add(reval));
        prop_assert!(due_later.contains("peer-a"));

        let t_exp = t0.saturating_add(ttl);
        prop_assert_eq!(state.stale_observation_count(t_exp), 1);
        let topo_stale = state.topology(t_exp);
        prop_assert!(topo_stale.stale_observers.contains("peer-a"));
        prop_assert!(topo_stale.links.is_empty());
        prop_assert!(topo_stale.has_gaps());

        let diff = changes(&topo_fresh, &topo_stale);
        prop_assert!(diff.went_stale.contains("peer-a"));
        prop_assert!(diff.links_lost.contains(&("peer-a".to_owned(), "peer-b".to_owned())));
        prop_assert!(diff.lost_sight.contains("peer-a"));
        prop_assert!(diff.lost_sight.contains("peer-b"));
        prop_assert!(diff.vanished.is_empty());

        state.set_mode(RoutingMode::Static);
        prop_assert_eq!(state.mode(), RoutingMode::Static);
        prop_assert_eq!(state.topology(t_exp).links, static_links);
        prop_assert!(state.validation_due(t_exp).is_empty());

        prop_assert_eq!(state.prune(t_exp), 1);
        prop_assert_eq!(state.held_observation_count(), 0);
    }

    #[test]
    fn routing_state_refusal_paths(
        seed in any::<[u8; 32]>(),
        t0 in 200u64..10_000,
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let vk = sk.verifying_key().to_bytes();
        let scope = "scope-main";
        let gate = make_gate("peer-a", vk, scope);
        let policy = RoutingPolicy {
            mode: RoutingMode::Dynamic,
            max_ttl: 100,
            revalidate_after: 50,
            configured_peers: BTreeSet::new(),
            static_links: BTreeSet::new(),
        };
        let mut state = RoutingState::new(scope.to_owned(), gate, policy);

        // Malformed payload
        let env_bad = sign_envelope(&sk, "peer-a", scope, b"not-an-obs", [1u8; 32], t0);
        prop_assert_eq!(
            state.ingest(IngressPath::Remote, &env_bad, t0),
            Err(Refusal::Malformed)
        );

        // ObserverMismatch
        let obs_wrong_observer = RouteObservation {
            observer: "peer-z".to_owned(),
            scope: scope.to_owned(),
            observed_at: t0,
            expires_at: t0.saturating_add(50),
            links: BTreeMap::new(),
        };
        let env_obs = sign_envelope(&sk, "peer-a", scope, &obs_wrong_observer.encode(), [2u8; 32], t0);
        prop_assert_eq!(
            state.ingest(IngressPath::Remote, &env_obs, t0),
            Err(Refusal::ObserverMismatch)
        );

        // ScopeMismatch
        let obs_wrong_scope = RouteObservation {
            observer: "peer-a".to_owned(),
            scope: "other-scope".to_owned(),
            observed_at: t0,
            expires_at: t0.saturating_add(50),
            links: BTreeMap::new(),
        };
        let env_scope = sign_envelope(&sk, "peer-a", scope, &obs_wrong_scope.encode(), [3u8; 32], t0);
        prop_assert_eq!(
            state.ingest(IngressPath::Remote, &env_scope, t0),
            Err(Refusal::ScopeMismatch)
        );

        // TimeMismatch
        let obs_wrong_time = RouteObservation {
            observer: "peer-a".to_owned(),
            scope: scope.to_owned(),
            observed_at: t0.saturating_sub(1),
            expires_at: t0.saturating_add(50),
            links: BTreeMap::new(),
        };
        let env_time = sign_envelope(&sk, "peer-a", scope, &obs_wrong_time.encode(), [4u8; 32], t0);
        prop_assert_eq!(
            state.ingest(IngressPath::Remote, &env_time, t0),
            Err(Refusal::TimeMismatch)
        );

        // BadExpiry
        let obs_bad_exp = RouteObservation {
            observer: "peer-a".to_owned(),
            scope: scope.to_owned(),
            observed_at: t0,
            expires_at: t0,
            links: BTreeMap::new(),
        };
        let env_exp = sign_envelope(&sk, "peer-a", scope, &obs_bad_exp.encode(), [5u8; 32], t0);
        prop_assert_eq!(
            state.ingest(IngressPath::Remote, &env_exp, t0),
            Err(Refusal::BadExpiry)
        );

        // TtlTooLong
        let obs_long = RouteObservation {
            observer: "peer-a".to_owned(),
            scope: scope.to_owned(),
            observed_at: t0,
            expires_at: t0.saturating_add(101),
            links: BTreeMap::new(),
        };
        let env_long = sign_envelope(&sk, "peer-a", scope, &obs_long.encode(), [6u8; 32], t0);
        prop_assert_eq!(
            state.ingest(IngressPath::Remote, &env_long, t0),
            Err(Refusal::TtlTooLong)
        );

        // Valid insert, then Conflict (same time, different links) and Superseded (older time)
        let obs_ok = RouteObservation {
            observer: "peer-a".to_owned(),
            scope: scope.to_owned(),
            observed_at: t0,
            expires_at: t0.saturating_add(50),
            links: BTreeMap::new(),
        };
        let env_ok = sign_envelope(&sk, "peer-a", scope, &obs_ok.encode(), [7u8; 32], t0);
        prop_assert_eq!(state.ingest(IngressPath::Remote, &env_ok, t0), Ok(()));

        let mut conflict_links = BTreeMap::new();
        conflict_links.insert("peer-b".to_owned(), LinkStatus::Reachable);
        let obs_conflict = RouteObservation {
            observer: "peer-a".to_owned(),
            scope: scope.to_owned(),
            observed_at: t0,
            expires_at: t0.saturating_add(50),
            links: conflict_links,
        };
        let env_conflict = sign_envelope(&sk, "peer-a", scope, &obs_conflict.encode(), [8u8; 32], t0);
        prop_assert_eq!(
            state.ingest(IngressPath::Remote, &env_conflict, t0),
            Err(Refusal::Conflict)
        );

        let obs_older = RouteObservation {
            observer: "peer-a".to_owned(),
            scope: scope.to_owned(),
            observed_at: t0.saturating_sub(5),
            expires_at: t0.saturating_add(45),
            links: BTreeMap::new(),
        };
        let env_older = sign_envelope(
            &sk,
            "peer-a",
            scope,
            &obs_older.encode(),
            [9u8; 32],
            t0.saturating_sub(5),
        );
        prop_assert_eq!(
            state.ingest(IngressPath::Remote, &env_older, t0),
            Err(Refusal::Superseded)
        );
    }
}

#[test]
fn changes_distinguishes_vanished_from_lost_sight() {
    let mut before = PartialTopology::default();
    before.current_observers.insert("peer-a".to_owned());
    before
        .links
        .insert(("peer-a".to_owned(), "peer-b".to_owned()));
    before
        .links
        .insert(("peer-a".to_owned(), "peer-c".to_owned()));

    let mut after = PartialTopology::default();
    after.current_observers.insert("peer-a".to_owned());
    after
        .down
        .insert(("peer-a".to_owned(), "peer-b".to_owned()));

    let diff = changes(&before, &after);
    assert!(diff.vanished.contains("peer-b"));
    assert!(!diff.lost_sight.contains("peer-b"));
    assert!(diff.lost_sight.contains("peer-c"));
    assert!(!diff.vanished.contains("peer-c"));
}

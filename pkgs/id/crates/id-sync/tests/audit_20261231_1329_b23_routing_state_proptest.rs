//! Property-based tests for `b23_routing_state` canonical observation codec,
//! B32-gated ingest refusal matrix, freshness/pruning lifecycle, static-mode
//! rollback, and topology diff classification.
//!
//! Refs #4406, #25105.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b23_routing_state::{
    LinkStatus, PartialTopology, Refusal, RouteObservation, RoutingMode, RoutingPolicy,
    RoutingState, changes,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, RejectReason, SignerAuthorization, sign_envelope,
};
use proptest::prelude::*;

fn make_gate(scope: &str, key_a: &SigningKey, key_b: &SigningKey) -> IngestGate {
    let mut scopes = BTreeSet::new();
    scopes.insert(scope.to_owned());
    IngestGate::new(
        vec![
            SignerAuthorization {
                identity: "peer-a".to_owned(),
                verifying_key: key_a.verifying_key().to_bytes(),
                scopes: scopes.clone(),
            },
            SignerAuthorization {
                identity: "peer-b".to_owned(),
                verifying_key: key_b.verifying_key().to_bytes(),
                scopes,
            },
        ],
        FreshnessWindow {
            max_age: 1_000,
            max_future_skew: 10,
        },
    )
}

fn make_policy(mode: RoutingMode, max_ttl: u64, revalidate_after: u64) -> RoutingPolicy {
    let mut configured_peers = BTreeSet::new();
    configured_peers.insert("peer-a".to_owned());
    configured_peers.insert("peer-b".to_owned());
    configured_peers.insert("peer-c".to_owned());

    let mut static_links = BTreeSet::new();
    static_links.insert(("peer-a".to_owned(), "peer-b".to_owned()));

    RoutingPolicy {
        mode,
        max_ttl,
        revalidate_after,
        configured_peers,
        static_links,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Canonical `RouteObservation::encode` / `decode` round-trips cleanly and
    /// rejects trailing bytes as well as self-referential links.
    #[test]
    fn route_observation_encode_decode_roundtrip_and_canonical_rejection(
        observed_at in 1u64..100_000,
        ttl in 1u64..10_000,
        peer_b_up in any::<bool>(),
        peer_c_up in any::<bool>(),
        extra_byte in any::<u8>(),
    ) {
        let mut links = BTreeMap::new();
        links.insert(
            "peer-b".to_owned(),
            if peer_b_up { LinkStatus::Reachable } else { LinkStatus::Unreachable },
        );
        links.insert(
            "peer-c".to_owned(),
            if peer_c_up { LinkStatus::Reachable } else { LinkStatus::Unreachable },
        );

        let obs = RouteObservation {
            observer: "peer-a".to_owned(),
            scope: "fleet-1".to_owned(),
            observed_at,
            expires_at: observed_at + ttl,
            links,
        };

        let bytes = obs.encode();
        let decoded = RouteObservation::decode(&bytes);
        prop_assert_eq!(decoded, Some(obs.clone()));
        prop_assert_eq!(obs.ttl(), ttl);
        prop_assert!(!obs.is_expired(observed_at));
        prop_assert!(obs.is_expired(observed_at + ttl));
        prop_assert_eq!(obs.reachable_count() + obs.unreachable_count(), obs.links.len());

        // Trailing bytes are rejected by canonical decoding.
        let mut trailed = bytes.clone();
        trailed.push(extra_byte);
        prop_assert_eq!(RouteObservation::decode(&trailed), None);

        // Self-links are rejected on decode.
        let mut self_links = obs.links.clone();
        self_links.insert("peer-a".to_owned(), LinkStatus::Reachable);
        let bad_self = RouteObservation {
            links: self_links,
            ..obs
        };
        prop_assert_eq!(RouteObservation::decode(&bad_self.encode()), None);
    }

    /// `RoutingState::ingest` enforces B32 admission and all semantic refusal
    /// classes (`Malformed`, `ObserverMismatch`, `ScopeMismatch`, `TimeMismatch`,
    /// `BadExpiry`, `TtlTooLong`, `Conflict`, `Superseded`, `Gate(Unsigned)`).
    #[test]
    fn routing_state_ingest_refusal_matrix_preserves_state(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        observed_at in 500u64..50_000,
        ttl in 10u64..400,
        path_idx in 0usize..5,
    ) {
        prop_assume!(seed_a != seed_b);
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let path = IngressPath::ALL[path_idx];
        let scope = "fleet-1";

        let gate = make_gate(scope, &key_a, &key_b);
        let policy = make_policy(RoutingMode::Dynamic, 500, 100);
        let mut state = RoutingState::new(scope.to_owned(), gate, policy);

        let mut links = BTreeMap::new();
        links.insert("peer-b".to_owned(), LinkStatus::Reachable);
        let valid_obs = RouteObservation {
            observer: "peer-a".to_owned(),
            scope: scope.to_owned(),
            observed_at,
            expires_at: observed_at + ttl,
            links: links.clone(),
        };

        // 1. Unsigned envelope is refused at the B32 gate.
        let mut unsigned = sign_envelope(&key_a, "peer-a", scope, &valid_obs.encode(), [1u8; 32], observed_at);
        unsigned.signature = None;
        prop_assert_eq!(state.ingest(path, &unsigned, observed_at), Err(Refusal::Gate(RejectReason::Unsigned)));

        // 2. Malformed observation bytes.
        let malformed = sign_envelope(&key_a, "peer-a", scope, b"not-a-valid-observation", [2u8; 32], observed_at);
        prop_assert_eq!(state.ingest(path, &malformed, observed_at), Err(Refusal::Malformed));

        // 3. Observer mismatch (signed by peer-a, observation claims peer-b).
        // Links must not name peer-b: a self-link fails canonical decode and
        // ingest refuses Malformed before ever reaching the observer check.
        let mut wrong_links = BTreeMap::new();
        wrong_links.insert("peer-c".to_owned(), LinkStatus::Reachable);
        let wrong_obs = RouteObservation {
            observer: "peer-b".to_owned(),
            links: wrong_links,
            ..valid_obs.clone()
        };
        let env_wrong_obs = sign_envelope(&key_a, "peer-a", scope, &wrong_obs.encode(), [3u8; 32], observed_at);
        prop_assert_eq!(state.ingest(path, &env_wrong_obs, observed_at), Err(Refusal::ObserverMismatch));

        // 4. Scope mismatch.
        let wrong_scope = RouteObservation { scope: "fleet-other".to_owned(), ..valid_obs.clone() };
        let env_wrong_scope = sign_envelope(&key_a, "peer-a", scope, &wrong_scope.encode(), [4u8; 32], observed_at);
        prop_assert_eq!(state.ingest(path, &env_wrong_scope, observed_at), Err(Refusal::ScopeMismatch));

        // 5. Time mismatch (envelope issued_at != observation observed_at).
        let env_wrong_time = sign_envelope(&key_a, "peer-a", scope, &valid_obs.encode(), [5u8; 32], observed_at + 1);
        prop_assert_eq!(state.ingest(path, &env_wrong_time, observed_at + 1), Err(Refusal::TimeMismatch));

        // 6. Bad expiry (expires_at <= observed_at).
        let bad_exp = RouteObservation { expires_at: observed_at, ..valid_obs.clone() };
        let env_bad_exp = sign_envelope(&key_a, "peer-a", scope, &bad_exp.encode(), [6u8; 32], observed_at);
        prop_assert_eq!(state.ingest(path, &env_bad_exp, observed_at), Err(Refusal::BadExpiry));

        // 7. TTL too long (> max_ttl = 500).
        let long_ttl = RouteObservation { expires_at: observed_at + 501, ..valid_obs.clone() };
        let env_long_ttl = sign_envelope(&key_a, "peer-a", scope, &long_ttl.encode(), [7u8; 32], observed_at);
        prop_assert_eq!(state.ingest(path, &env_long_ttl, observed_at), Err(Refusal::TtlTooLong));

        // None of the refusals mutated held observations.
        prop_assert_eq!(state.held_observation_count(), 0);

        // 8. Valid observation is admitted.
        let env_ok = sign_envelope(&key_a, "peer-a", scope, &valid_obs.encode(), [8u8; 32], observed_at);
        prop_assert_eq!(state.ingest(path, &env_ok, observed_at), Ok(()));
        prop_assert_eq!(state.held_observation_count(), 1);

        // 9. A different observation at the same observed_at (fresh event_id)
        // is a Conflict; resubmitting the identical observation is Superseded.
        let mut conflict_links = BTreeMap::new();
        conflict_links.insert("peer-b".to_owned(), LinkStatus::Unreachable);
        let conflict_obs = RouteObservation { links: conflict_links, ..valid_obs.clone() };
        let env_conflict = sign_envelope(&key_a, "peer-a", scope, &conflict_obs.encode(), [9u8; 32], observed_at);
        prop_assert_eq!(state.ingest(path, &env_conflict, observed_at), Err(Refusal::Conflict));

        // 10. Older observed_at with fresh event_id is Superseded.
        let older_obs = RouteObservation {
            observed_at: observed_at - 1,
            expires_at: observed_at - 1 + ttl,
            ..valid_obs
        };
        let env_older = sign_envelope(&key_a, "peer-a", scope, &older_obs.encode(), [10u8; 32], observed_at - 1);
        prop_assert_eq!(state.ingest(path, &env_older, observed_at), Err(Refusal::Superseded));
    }

    /// `topology`, `validation_due`, and `prune` track freshness, revalidation
    /// windows, stale observers, and unobserved configured peers consistently.
    #[test]
    fn routing_state_topology_validation_due_and_prune_lifecycle(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        t0 in 100u64..10_000,
        ttl in 60u64..300,
    ) {
        prop_assume!(seed_a != seed_b);
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let scope = "fleet-1";

        let gate = make_gate(scope, &key_a, &key_b);
        let policy = make_policy(RoutingMode::Dynamic, 500, 40);
        let mut state = RoutingState::new(scope.to_owned(), gate, policy);

        let mut links = BTreeMap::new();
        links.insert("peer-b".to_owned(), LinkStatus::Reachable);
        let obs = RouteObservation {
            observer: "peer-a".to_owned(),
            scope: scope.to_owned(),
            observed_at: t0,
            expires_at: t0 + ttl,
            links,
        };
        let env = sign_envelope(&key_a, "peer-a", scope, &obs.encode(), [21u8; 32], t0);
        prop_assert_eq!(state.ingest(IngressPath::Remote, &env, t0), Ok(()));

        // Fresh at t0: peer-a is current, peer-c is unobserved, peer-a not due for validation.
        let topo_fresh = state.topology(t0);
        prop_assert!(topo_fresh.current_observers.contains("peer-a"));
        prop_assert!(topo_fresh.stale_observers.is_empty());
        prop_assert!(topo_fresh.unobserved.contains("peer-c"));
        prop_assert!(topo_fresh.has_gaps());
        prop_assert!(!state.validation_due(t0).contains("peer-a"));
        prop_assert!(state.validation_due(t0).contains("peer-b"));
        prop_assert!(state.validation_due(t0).contains("peer-c"));

        // At t0 + 40 (revalidation interval, still before expiry): current but due for validation.
        let t_reval = t0 + 40;
        prop_assert_eq!(state.stale_observation_count(t_reval), 0);
        prop_assert!(state.validation_due(t_reval).contains("peer-a"));

        // At expiry: peer-a moves to stale_observers, prune drops it.
        let t_exp = t0 + ttl;
        let topo_stale = state.topology(t_exp);
        prop_assert!(topo_stale.current_observers.is_empty());
        prop_assert!(topo_stale.stale_observers.contains("peer-a"));
        prop_assert_eq!(state.stale_observation_count(t_exp), 1);
        prop_assert_eq!(state.prune(t_exp), 1);
        prop_assert_eq!(state.held_observation_count(), 0);
    }

    /// `RoutingMode::Static` serves configured static links, suppresses
    /// revalidation, and preserves held dynamic observations across mode toggles.
    #[test]
    fn routing_state_static_mode_rollback_ignores_dynamic_and_skips_validation(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        t0 in 100u64..10_000,
    ) {
        prop_assume!(seed_a != seed_b);
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let scope = "fleet-1";

        let gate = make_gate(scope, &key_a, &key_b);
        let policy = make_policy(RoutingMode::Dynamic, 500, 30);
        let expected_static = policy.static_links.clone();
        let mut state = RoutingState::new(scope.to_owned(), gate, policy);

        let mut links = BTreeMap::new();
        links.insert("peer-c".to_owned(), LinkStatus::Reachable);
        let obs = RouteObservation {
            observer: "peer-a".to_owned(),
            scope: scope.to_owned(),
            observed_at: t0,
            expires_at: t0 + 120,
            links,
        };
        let env = sign_envelope(&key_a, "peer-a", scope, &obs.encode(), [31u8; 32], t0);
        prop_assert_eq!(state.ingest(IngressPath::Internal, &env, t0), Ok(()));

        state.set_mode(RoutingMode::Static);
        prop_assert_eq!(state.mode(), RoutingMode::Static);
        let static_topo = state.topology(t0);
        prop_assert_eq!(static_topo.links, expected_static);
        prop_assert!(static_topo.current_observers.is_empty());
        prop_assert!(static_topo.stale_observers.is_empty());
        prop_assert!(state.validation_due(t0).is_empty());

        // Switching back to Dynamic restores the dynamic observation.
        state.set_mode(RoutingMode::Dynamic);
        let dyn_topo = state.topology(t0);
        prop_assert!(dyn_topo.links.contains(&("peer-a".to_owned(), "peer-c".to_owned())));
        prop_assert!(dyn_topo.current_observers.contains("peer-a"));
    }

    /// `changes(before, after)` classifies `appeared`, `vanished`, `lost_sight`,
    /// `went_stale`, `links_added`, and `links_lost` without overlap.
    #[test]
    fn topology_changes_tracks_appeared_vanished_lost_sight_and_links(
        include_vanished in any::<bool>(),
        include_lost_sight in any::<bool>(),
        include_appeared in any::<bool>(),
    ) {
        let mut before = PartialTopology::default();
        let mut after = PartialTopology::default();

        if include_vanished {
            before.links.insert(("obs-1".to_owned(), "peer-v".to_owned()));
            after.down.insert(("obs-1".to_owned(), "peer-v".to_owned()));
        }
        if include_lost_sight {
            before.links.insert(("obs-2".to_owned(), "peer-l".to_owned()));
            after.stale_observers.insert("obs-2".to_owned());
        }
        if include_appeared {
            after.links.insert(("obs-1".to_owned(), "peer-new".to_owned()));
        }

        // Reflexive diff is always empty.
        prop_assert!(changes(&before, &before).is_empty());
        prop_assert!(changes(&after, &after).is_empty());

        let diff = changes(&before, &after);
        prop_assert_eq!(diff.vanished.contains("peer-v"), include_vanished);
        prop_assert!(!diff.lost_sight.contains("peer-v"));
        prop_assert_eq!(diff.lost_sight.contains("peer-l"), include_lost_sight);
        prop_assert!(!diff.vanished.contains("peer-l"));
        prop_assert_eq!(diff.went_stale.contains("obs-2"), include_lost_sight);
        prop_assert_eq!(diff.appeared.contains("peer-new"), include_appeared);
        prop_assert_eq!(
            diff.links_added.contains(&("obs-1".to_owned(), "peer-new".to_owned())),
            include_appeared
        );
        prop_assert_eq!(
            diff.links_lost.contains(&("obs-1".to_owned(), "peer-v".to_owned())),
            include_vanished
        );
    }
}

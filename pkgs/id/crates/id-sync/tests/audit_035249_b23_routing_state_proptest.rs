//! Property-based tests for `federation::slices::b23_routing_state` encoding,
//! admission refusal paths, expiry/pruning, static rollback, and topology change detection.
//!
//! Run 167 audit batch (`id-sync-audit-035249-b23-routing-state-v1`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b23_routing_state::{
    LinkStatus, OBSERVATION_DOMAIN, PartialTopology, Refusal, RouteObservation, RoutingMode,
    RoutingPolicy, RoutingState, changes,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, SignerAuthorization, sign_envelope,
};
use proptest::prelude::*;

fn peer_id_strategy() -> impl Strategy<Value = String> {
    "peer-[a-z0-9]{1,8}"
}

fn scope_strategy() -> impl Strategy<Value = String> {
    "scope-[a-z0-9]{1,8}"
}

fn link_status_strategy() -> impl Strategy<Value = LinkStatus> {
    prop_oneof![Just(LinkStatus::Reachable), Just(LinkStatus::Unreachable)]
}

fn partial_topology_strategy() -> impl Strategy<Value = PartialTopology> {
    (
        prop::collection::btree_set((peer_id_strategy(), peer_id_strategy()), 0..8),
        prop::collection::btree_set((peer_id_strategy(), peer_id_strategy()), 0..8),
        prop::collection::btree_set(peer_id_strategy(), 0..8),
        prop::collection::btree_set(peer_id_strategy(), 0..8),
        prop::collection::btree_set(peer_id_strategy(), 0..8),
    )
        .prop_map(|(links, down, current_observers, stale_observers, unobserved)| {
            PartialTopology {
                links,
                down,
                current_observers,
                stale_observers,
                unobserved,
            }
        })
}

fn make_gate(
    signers: &[(&str, &SigningKey, &str)],
    max_age: u64,
    max_future_skew: u64,
) -> IngestGate {
    let auths = signers
        .iter()
        .map(|(id, sk, scope)| {
            let mut scopes = BTreeSet::new();
            scopes.insert((*scope).to_owned());
            SignerAuthorization {
                identity: (*id).to_owned(),
                verifying_key: sk.verifying_key().to_bytes(),
                scopes,
            }
        })
        .collect();
    IngestGate::new(
        auths,
        FreshnessWindow {
            max_age,
            max_future_skew,
        },
    )
}

proptest! {
    #[test]
    fn prop_route_observation_encode_decode_roundtrip_and_counts(
        observer in peer_id_strategy(),
        scope in scope_strategy(),
        observed_at in any::<u64>(),
        expires_at in any::<u64>(),
        now in any::<u64>(),
        raw_links in prop::collection::btree_map(peer_id_strategy(), link_status_strategy(), 0..12),
    ) {
        let mut links = raw_links;
        links.remove(&observer);

        let obs = RouteObservation {
            observer,
            scope,
            observed_at,
            expires_at,
            links,
        };
        let encoded = obs.encode();
        prop_assert!(encoded.starts_with(OBSERVATION_DOMAIN));
        let decoded = RouteObservation::decode(&encoded);
        prop_assert_eq!(decoded.as_ref(), Some(&obs));
        prop_assert_eq!(obs.ttl(), expires_at.saturating_sub(observed_at));
        prop_assert_eq!(obs.is_expired(now), now >= expires_at);
        prop_assert_eq!(obs.reachable_count() + obs.unreachable_count(), obs.links.len());
    }

    #[test]
    fn prop_decode_rejects_corrupted_domain_trailing_bytes_empty_observer_and_self_link(
        observer in peer_id_strategy(),
        scope in scope_strategy(),
        observed_at in 1u64..10_000,
        ttl in 1u64..1_000,
        extra_byte in any::<u8>(),
        bad_tag in prop_oneof![Just(0u8), 3u8..=255u8],
    ) {
        let mut links = BTreeMap::new();
        let other = format!("{observer}-other");
        links.insert(other, LinkStatus::Reachable);

        let valid = RouteObservation {
            observer: observer.clone(),
            scope: scope.clone(),
            observed_at,
            expires_at: observed_at + ttl,
            links,
        };
        let encoded = valid.encode();

        // Trailing byte rejected
        let mut with_trailing = encoded.clone();
        with_trailing.push(extra_byte);
        prop_assert!(RouteObservation::decode(&with_trailing).is_none());

        // Corrupted domain prefix rejected
        let mut bad_domain = encoded.clone();
        if let Some(first) = bad_domain.first_mut() {
            *first ^= 0xff;
        }
        prop_assert!(RouteObservation::decode(&bad_domain).is_none());

        // Invalid status tag on the single link rejected (last byte is status tag)
        let mut bad_status = encoded;
        if let Some(last) = bad_status.last_mut() {
            *last = bad_tag;
        }
        prop_assert!(RouteObservation::decode(&bad_status).is_none());

        // Empty observer rejected
        let empty_obs = RouteObservation {
            observer: String::new(),
            scope: scope.clone(),
            observed_at,
            expires_at: observed_at + ttl,
            links: BTreeMap::new(),
        };
        prop_assert!(RouteObservation::decode(&empty_obs.encode()).is_none());

        // Self-link rejected
        let mut self_links = BTreeMap::new();
        self_links.insert(observer.clone(), LinkStatus::Reachable);
        let self_obs = RouteObservation {
            observer,
            scope,
            observed_at,
            expires_at: observed_at + ttl,
            links: self_links,
        };
        prop_assert!(RouteObservation::decode(&self_obs.encode()).is_none());
    }

    #[test]
    fn prop_routing_state_ingest_refuses_bad_expiry_ttl_mismatch_and_supersede(
        key_bytes in any::<[u8; 32]>(),
        observed_at in 100u64..10_000,
        max_ttl in 10u64..500,
        excess_ttl in 1u64..200,
        time_delta in 1u64..50,
    ) {
        let sk = SigningKey::from_bytes(&key_bytes);
        let scope = "fleet-main";
        let observer = "peer-alpha";
        let gate = make_gate(&[(observer, &sk, scope)], 1_000, 100);
        let policy = RoutingPolicy {
            mode: RoutingMode::Dynamic,
            max_ttl,
            revalidate_after: 5,
            configured_peers: BTreeSet::from([observer.to_owned()]),
            static_links: BTreeSet::new(),
        };
        let mut state = RoutingState::new(scope.to_owned(), gate, policy);
        let path = IngressPath::ALL[0];

        // 1. BadExpiry (expires_at == observed_at)
        let bad_exp = RouteObservation {
            observer: observer.to_owned(),
            scope: scope.to_owned(),
            observed_at,
            expires_at: observed_at,
            links: BTreeMap::new(),
        };
        let env_bad_exp = sign_envelope(&sk, observer, scope, &bad_exp.encode(), [1u8; 32], observed_at);
        prop_assert_eq!(state.ingest(path, &env_bad_exp, observed_at), Err(Refusal::BadExpiry));

        // 2. TtlTooLong (expires_at - observed_at > max_ttl)
        let too_long = RouteObservation {
            observer: observer.to_owned(),
            scope: scope.to_owned(),
            observed_at,
            expires_at: observed_at + max_ttl + excess_ttl,
            links: BTreeMap::new(),
        };
        let env_too_long = sign_envelope(&sk, observer, scope, &too_long.encode(), [2u8; 32], observed_at);
        prop_assert_eq!(state.ingest(path, &env_too_long, observed_at), Err(Refusal::TtlTooLong));

        // 3. TimeMismatch
        let time_mis = RouteObservation {
            observer: observer.to_owned(),
            scope: scope.to_owned(),
            observed_at: observed_at - time_delta,
            expires_at: observed_at,
            links: BTreeMap::new(),
        };
        let env_time_mis = sign_envelope(&sk, observer, scope, &time_mis.encode(), [3u8; 32], observed_at);
        prop_assert_eq!(state.ingest(path, &env_time_mis, observed_at), Err(Refusal::TimeMismatch));

        // 4. ObserverMismatch
        let obs_mis = RouteObservation {
            observer: "peer-other".to_owned(),
            scope: scope.to_owned(),
            observed_at,
            expires_at: observed_at + max_ttl,
            links: BTreeMap::new(),
        };
        let env_obs_mis = sign_envelope(&sk, observer, scope, &obs_mis.encode(), [4u8; 32], observed_at);
        prop_assert_eq!(state.ingest(path, &env_obs_mis, observed_at), Err(Refusal::ObserverMismatch));

        // 5. Valid ingest succeeds, then older observation is Superseded
        let valid = RouteObservation {
            observer: observer.to_owned(),
            scope: scope.to_owned(),
            observed_at,
            expires_at: observed_at + max_ttl,
            links: BTreeMap::new(),
        };
        let env_ok = sign_envelope(&sk, observer, scope, &valid.encode(), [5u8; 32], observed_at);
        prop_assert_eq!(state.ingest(path, &env_ok, observed_at), Ok(()));
        prop_assert_eq!(state.held_observation_count(), 1);
        prop_assert_eq!(state.observation(observer), Some(&valid));

        let older = RouteObservation {
            observer: observer.to_owned(),
            scope: scope.to_owned(),
            observed_at: observed_at - 1,
            expires_at: observed_at - 1 + max_ttl,
            links: BTreeMap::new(),
        };
        let env_older = sign_envelope(&sk, observer, scope, &older.encode(), [6u8; 32], observed_at - 1);
        prop_assert_eq!(state.ingest(path, &env_older, observed_at), Err(Refusal::Superseded));
    }

    #[test]
    fn prop_topology_and_prune_expiry_partition_and_static_mode(
        key_a in any::<[u8; 32]>(),
        key_b in any::<[u8; 32]>(),
        ttl_a in 10u64..100,
        ttl_b in 10u64..100,
        offset in 0u64..150,
    ) {
        let sk_a = SigningKey::from_bytes(&key_a);
        let sk_b = SigningKey::from_bytes(&key_b);
        let scope = "fleet-topo";
        let base_t = 1_000u64;
        let gate = make_gate(&[("peer-a", &sk_a, scope), ("peer-b", &sk_b, scope)], 500, 50);
        let static_links = BTreeSet::from([("peer-a".to_owned(), "peer-static".to_owned())]);
        let policy = RoutingPolicy {
            mode: RoutingMode::Dynamic,
            max_ttl: 200,
            revalidate_after: 20,
            configured_peers: BTreeSet::from(["peer-a".to_owned(), "peer-b".to_owned(), "peer-c".to_owned()]),
            static_links: static_links.clone(),
        };
        let mut state = RoutingState::new(scope.to_owned(), gate, policy);
        let path = IngressPath::ALL[0];

        let obs_a = RouteObservation {
            observer: "peer-a".to_owned(),
            scope: scope.to_owned(),
            observed_at: base_t,
            expires_at: base_t + ttl_a,
            links: BTreeMap::from([("peer-b".to_owned(), LinkStatus::Reachable)]),
        };
        let obs_b = RouteObservation {
            observer: "peer-b".to_owned(),
            scope: scope.to_owned(),
            observed_at: base_t,
            expires_at: base_t + ttl_b,
            links: BTreeMap::from([("peer-a".to_owned(), LinkStatus::Unreachable)]),
        };
        let env_a = sign_envelope(&sk_a, "peer-a", scope, &obs_a.encode(), [10u8; 32], base_t);
        let env_b = sign_envelope(&sk_b, "peer-b", scope, &obs_b.encode(), [11u8; 32], base_t);
        prop_assert_eq!(state.ingest(path, &env_a, base_t), Ok(()));
        prop_assert_eq!(state.ingest(path, &env_b, base_t), Ok(()));

        let now = base_t + offset;
        let topo = state.topology(now);
        prop_assert_eq!(
            topo.current_observers.len() + topo.stale_observers.len(),
            state.held_observation_count()
        );
        prop_assert!(topo.current_observers.is_disjoint(&topo.stale_observers));
        prop_assert_eq!(state.stale_observation_count(now), topo.stale_observers.len());
        // peer-c is configured but never observed
        prop_assert!(topo.unobserved.contains("peer-c"));
        prop_assert!(topo.has_gaps());

        // Static mode returns static links and empty validation_due
        state.set_mode(RoutingMode::Static);
        prop_assert_eq!(state.mode(), RoutingMode::Static);
        prop_assert_eq!(state.topology(now).links, static_links);
        prop_assert!(state.validation_due(now).is_empty());

        // Prune removes exactly the stale observations
        let expected_pruned = state.stale_observation_count(now);
        let pruned = state.prune(now);
        prop_assert_eq!(pruned, expected_pruned);
        prop_assert_eq!(state.stale_observation_count(now), 0);
    }

    #[test]
    fn prop_changes_reflexive_empty_and_disjoint_vanished_lost_sight(
        before in partial_topology_strategy(),
        after in partial_topology_strategy(),
    ) {
        prop_assert!(changes(&before, &before).is_empty());
        prop_assert!(changes(&after, &after).is_empty());

        let diff = changes(&before, &after);
        let up_before = before.reachable();
        let up_after = after.reachable();

        let expected_appeared: BTreeSet<String> = up_after.difference(&up_before).cloned().collect();
        let expected_gone: BTreeSet<String> = up_before.difference(&up_after).cloned().collect();
        let union_gone: BTreeSet<String> = diff.vanished.union(&diff.lost_sight).cloned().collect();

        prop_assert_eq!(&diff.appeared, &expected_appeared);
        prop_assert!(diff.vanished.is_disjoint(&diff.lost_sight));
        prop_assert_eq!(union_gone, expected_gone);

        let expected_added: BTreeSet<_> = after.links.difference(&before.links).cloned().collect();
        let expected_lost: BTreeSet<_> = before.links.difference(&after.links).cloned().collect();
        prop_assert_eq!(diff.links_added, expected_added);
        prop_assert_eq!(diff.links_lost, expected_lost);
    }
}

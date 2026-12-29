//! Property-based audit suite for `id_sync::federation::slices::b23_routing_state`
//! (Refs #4406, #25105).
//!
//! Covers `RouteObservation` canonical encode/decode round-trips, fail-closed
//! wire validation, `RoutingState::ingest` refusal paths and monotonic freshness,
//! `PartialTopology` / `RoutingMode::Static` rollback / `validation_due` / `prune`
//! invariants, and `changes` set-partition laws.

#![allow(clippy::unwrap_used, clippy::expect_used)]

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

fn arb_status() -> impl Strategy<Value = LinkStatus> {
    prop_oneof![Just(LinkStatus::Reachable), Just(LinkStatus::Unreachable)]
}

fn arb_peer_id() -> impl Strategy<Value = String> {
    "peer-[a-z0-9]{1,10}"
}

fn make_gate(
    key: &SigningKey,
    identity: &str,
    scopes: &[&str],
    max_age: u64,
    max_future_skew: u64,
) -> IngestGate {
    let auth = SignerAuthorization {
        identity: identity.to_owned(),
        verifying_key: key.verifying_key().to_bytes(),
        scopes: scopes.iter().map(|s| (*s).to_owned()).collect(),
    };
    IngestGate::new(
        vec![auth],
        FreshnessWindow {
            max_age,
            max_future_skew,
        },
    )
}

fn make_policy(
    mode: RoutingMode,
    max_ttl: u64,
    revalidate_after: u64,
    configured: &[&str],
    static_links: &[(&str, &str)],
) -> RoutingPolicy {
    RoutingPolicy {
        mode,
        max_ttl,
        revalidate_after,
        configured_peers: configured.iter().map(|p| (*p).to_owned()).collect(),
        static_links: static_links
            .iter()
            .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
            .collect(),
    }
}

proptest! {
    #[test]
    fn route_observation_wire_roundtrip_helpers_and_fail_closed_decode(
        observer in "obs-[a-z0-9]{1,10}",
        scope in "[a-z0-9._-]{1,16}",
        observed_at in 0_u64..100_000,
        ttl in 0_u64..100_000,
        now in 0_u64..250_000,
        links in prop::collection::btree_map(arb_peer_id(), arb_status(), 0..8),
        extra in prop::collection::vec(any::<u8>(), 1..6),
        bad_tag in prop_oneof![Just(0_u8), 3_u8..=u8::MAX],
    ) {
        let expires_at = observed_at + ttl;
        let obs = RouteObservation {
            observer: observer.clone(),
            scope: scope.clone(),
            observed_at,
            expires_at,
            links: links.clone(),
        };

        prop_assert_eq!(obs.ttl(), ttl);
        prop_assert_eq!(obs.is_expired(now), now >= expires_at);
        prop_assert_eq!(obs.reachable_count() + obs.unreachable_count(), obs.links.len());

        let wire = obs.encode();
        prop_assert!(wire.starts_with(OBSERVATION_DOMAIN));
        let decoded = RouteObservation::decode(&wire).expect("canonical observation decodes");
        prop_assert_eq!(decoded, obs);

        // Trailing bytes must be rejected.
        let mut with_trailing = wire.clone();
        with_trailing.extend_from_slice(&extra);
        prop_assert_eq!(RouteObservation::decode(&with_trailing), None);

        // Corrupted domain prefix must be rejected.
        let mut bad_domain = wire.clone();
        bad_domain[0] ^= 0xFF;
        prop_assert_eq!(RouteObservation::decode(&bad_domain), None);

        // Truncated wire must be rejected.
        prop_assert_eq!(RouteObservation::decode(&wire[..wire.len() - 1]), None);

        // Empty observer must be rejected.
        let empty_obs = RouteObservation {
            observer: String::new(),
            scope: scope.clone(),
            observed_at,
            expires_at,
            links: BTreeMap::new(),
        };
        prop_assert_eq!(RouteObservation::decode(&empty_obs.encode()), None);

        // Self-link must be rejected.
        let mut self_links = BTreeMap::new();
        self_links.insert(observer.clone(), LinkStatus::Reachable);
        let self_obs = RouteObservation {
            observer,
            scope,
            observed_at,
            expires_at,
            links: self_links,
        };
        prop_assert_eq!(RouteObservation::decode(&self_obs.encode()), None);

        // Invalid status tag on last byte when at least one link exists must be rejected.
        if !links.is_empty() {
            let mut bad_status_wire = wire;
            if let Some(last) = bad_status_wire.last_mut() {
                *last = bad_tag;
            }
            prop_assert_eq!(RouteObservation::decode(&bad_status_wire), None);
        }
    }

    #[test]
    fn routing_state_ingest_refusals_and_monotonic_replacement(
        seed in any::<[u8; 32]>(),
        base_time in 1_000_u64..100_000,
        max_ttl in 20_u64..500,
        delta in 1_u64..15,
        id_base in any::<[u8; 32]>(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let observer = "obs-alpha";
        let scope = "scope-main";
        let gate = make_gate(&key, observer, &[scope, "scope-other"], 1_000, 1_000);
        let policy = make_policy(RoutingMode::Dynamic, max_ttl, 10, &[observer, "peer-b"], &[]);
        let mut state = RoutingState::new(scope.to_owned(), gate, policy);

        prop_assert_eq!(state.scope(), scope);
        prop_assert_eq!(state.mode(), RoutingMode::Dynamic);
        prop_assert_eq!(state.held_observation_count(), 0);

        let next_id = |n: u8| {
            let mut out = id_base;
            out[0] = out[0].wrapping_add(n);
            out
        };

        // 1. Malformed payload refused.
        let bad_env = sign_envelope(&key, observer, scope, b"not-a-route-obs", next_id(1), base_time);
        prop_assert_eq!(
            state.ingest(IngressPath::Remote, &bad_env, base_time),
            Err(Refusal::Malformed)
        );

        // 2. Observer mismatch refused.
        let wrong_obs = RouteObservation {
            observer: "obs-impostor".to_owned(),
            scope: scope.to_owned(),
            observed_at: base_time,
            expires_at: base_time + max_ttl,
            links: BTreeMap::new(),
        };
        let env_mismatch = sign_envelope(&key, observer, scope, &wrong_obs.encode(), next_id(2), base_time);
        prop_assert_eq!(
            state.ingest(IngressPath::Remote, &env_mismatch, base_time),
            Err(Refusal::ObserverMismatch)
        );

        // 3. Scope mismatch refused.
        let wrong_scope = RouteObservation {
            observer: observer.to_owned(),
            scope: "scope-other".to_owned(),
            observed_at: base_time,
            expires_at: base_time + max_ttl,
            links: BTreeMap::new(),
        };
        let env_scope = sign_envelope(&key, observer, scope, &wrong_scope.encode(), next_id(3), base_time);
        prop_assert_eq!(
            state.ingest(IngressPath::Remote, &env_scope, base_time),
            Err(Refusal::ScopeMismatch)
        );

        // 4. Time mismatch refused.
        let wrong_time = RouteObservation {
            observer: observer.to_owned(),
            scope: scope.to_owned(),
            observed_at: base_time + 1,
            expires_at: base_time + max_ttl,
            links: BTreeMap::new(),
        };
        let env_time = sign_envelope(&key, observer, scope, &wrong_time.encode(), next_id(4), base_time);
        prop_assert_eq!(
            state.ingest(IngressPath::Remote, &env_time, base_time),
            Err(Refusal::TimeMismatch)
        );

        // 5. Non-positive expiry refused.
        let bad_exp = RouteObservation {
            observer: observer.to_owned(),
            scope: scope.to_owned(),
            observed_at: base_time,
            expires_at: base_time,
            links: BTreeMap::new(),
        };
        let env_exp = sign_envelope(&key, observer, scope, &bad_exp.encode(), next_id(5), base_time);
        prop_assert_eq!(
            state.ingest(IngressPath::Remote, &env_exp, base_time),
            Err(Refusal::BadExpiry)
        );

        // 6. TTL exceeding policy max_ttl refused.
        let long_ttl = RouteObservation {
            observer: observer.to_owned(),
            scope: scope.to_owned(),
            observed_at: base_time,
            expires_at: base_time + max_ttl + 1,
            links: BTreeMap::new(),
        };
        let env_ttl = sign_envelope(&key, observer, scope, &long_ttl.encode(), next_id(6), base_time);
        prop_assert_eq!(
            state.ingest(IngressPath::Remote, &env_ttl, base_time),
            Err(Refusal::TtlTooLong)
        );

        // 7. Valid observation admitted.
        let mut links1 = BTreeMap::new();
        links1.insert("peer-b".to_owned(), LinkStatus::Reachable);
        let obs1 = RouteObservation {
            observer: observer.to_owned(),
            scope: scope.to_owned(),
            observed_at: base_time + delta,
            expires_at: base_time + delta + max_ttl,
            links: links1,
        };
        let env1 = sign_envelope(&key, observer, scope, &obs1.encode(), next_id(7), base_time + delta);
        prop_assert_eq!(state.ingest(IngressPath::Remote, &env1, base_time + delta), Ok(()));
        prop_assert_eq!(state.held_observation_count(), 1);
        prop_assert_eq!(state.observation(observer), Some(&obs1));

        // 8. Older observation refused as Superseded.
        let older_obs = RouteObservation {
            observer: observer.to_owned(),
            scope: scope.to_owned(),
            observed_at: base_time,
            expires_at: base_time + max_ttl,
            links: BTreeMap::new(),
        };
        let env_older = sign_envelope(&key, observer, scope, &older_obs.encode(), next_id(8), base_time);
        prop_assert_eq!(
            state.ingest(IngressPath::Remote, &env_older, base_time + delta),
            Err(Refusal::Superseded)
        );

        // 9. Identical observation with new event_id refused as Superseded.
        let env_dup = sign_envelope(&key, observer, scope, &obs1.encode(), next_id(9), base_time + delta);
        prop_assert_eq!(
            state.ingest(IngressPath::Remote, &env_dup, base_time + delta),
            Err(Refusal::Superseded)
        );

        // 10. Different observation at same timestamp refused as Conflict.
        let mut links_conflict = BTreeMap::new();
        links_conflict.insert("peer-b".to_owned(), LinkStatus::Unreachable);
        let obs_conflict = RouteObservation {
            observer: observer.to_owned(),
            scope: scope.to_owned(),
            observed_at: base_time + delta,
            expires_at: base_time + delta + max_ttl,
            links: links_conflict,
        };
        let env_conflict = sign_envelope(
            &key,
            observer,
            scope,
            &obs_conflict.encode(),
            next_id(10),
            base_time + delta,
        );
        prop_assert_eq!(
            state.ingest(IngressPath::Remote, &env_conflict, base_time + delta),
            Err(Refusal::Conflict)
        );

        // 11. Strictly newer observation replaces held one.
        let obs2 = RouteObservation {
            observer: observer.to_owned(),
            scope: scope.to_owned(),
            observed_at: base_time + delta + 1,
            expires_at: base_time + delta + 1 + max_ttl,
            links: BTreeMap::new(),
        };
        let env2 = sign_envelope(
            &key,
            observer,
            scope,
            &obs2.encode(),
            next_id(11),
            base_time + delta + 1,
        );
        prop_assert_eq!(state.ingest(IngressPath::Remote, &env2, base_time + delta + 1), Ok(()));
        prop_assert_eq!(state.observation(observer), Some(&obs2));
    }

    #[test]
    fn routing_state_topology_validation_due_static_rollback_and_prune(
        seed in any::<[u8; 32]>(),
        id_bytes in any::<[u8; 32]>(),
        t0 in 100_u64..10_000,
        revalidate_after in 5_u64..50,
        extra_ttl in 5_u64..100,
    ) {
        let ttl = revalidate_after + extra_ttl;
        let key = SigningKey::from_bytes(&seed);
        let observer = "obs-1";
        let scope = "s-topo";
        let gate = make_gate(&key, observer, &[scope], 1_000, 1_000);
        let policy = make_policy(
            RoutingMode::Dynamic,
            ttl + 10,
            revalidate_after,
            &[observer, "peer-up", "peer-missing"],
            &[(observer, "peer-static")],
        );
        let mut state = RoutingState::new(scope.to_owned(), gate, policy);

        let mut links = BTreeMap::new();
        links.insert("peer-up".to_owned(), LinkStatus::Reachable);
        let obs = RouteObservation {
            observer: observer.to_owned(),
            scope: scope.to_owned(),
            observed_at: t0,
            expires_at: t0 + ttl,
            links,
        };
        let env = sign_envelope(&key, observer, scope, &obs.encode(), id_bytes, t0);
        prop_assert_eq!(state.ingest(IngressPath::Internal, &env, t0), Ok(()));

        // Fresh before revalidation window.
        let topo_fresh = state.topology(t0);
        prop_assert!(topo_fresh.current_observers.contains(observer));
        prop_assert!(topo_fresh.stale_observers.is_empty());
        prop_assert!(topo_fresh.links.contains(&(observer.to_owned(), "peer-up".to_owned())));
        prop_assert!(topo_fresh.unobserved.contains("peer-missing"));
        prop_assert!(topo_fresh.has_gaps());
        prop_assert_eq!(state.stale_observation_count(t0), 0);

        let due_fresh = state.validation_due(t0 + revalidate_after - 1);
        prop_assert!(!due_fresh.contains(observer));
        prop_assert!(due_fresh.contains("peer-up"));
        prop_assert!(due_fresh.contains("peer-missing"));

        // Due for revalidation at t0 + revalidate_after while still fresh.
        let due_reval = state.validation_due(t0 + revalidate_after);
        prop_assert!(due_reval.contains(observer));

        // Expired at t0 + ttl.
        let topo_expired = state.topology(t0 + ttl);
        prop_assert!(topo_expired.current_observers.is_empty());
        prop_assert!(topo_expired.stale_observers.contains(observer));
        prop_assert!(topo_expired.links.is_empty());
        prop_assert_eq!(state.stale_observation_count(t0 + ttl), 1);

        // Static rollback ignores dynamic observations and disables validation_due.
        state.set_mode(RoutingMode::Static);
        prop_assert_eq!(state.mode(), RoutingMode::Static);
        let topo_static = state.topology(t0);
        prop_assert!(topo_static.links.contains(&(observer.to_owned(), "peer-static".to_owned())));
        prop_assert!(state.validation_due(t0 + ttl).is_empty());

        // Prune still removes expired dynamic state even in Static mode.
        prop_assert_eq!(state.prune(t0 + ttl - 1), 0);
        prop_assert_eq!(state.prune(t0 + ttl), 1);
        prop_assert_eq!(state.held_observation_count(), 0);
    }

    #[test]
    fn topology_changes_partition_and_reflexivity_laws(
        b_links in prop::collection::btree_set((arb_peer_id(), arb_peer_id()), 0..6),
        b_down in prop::collection::btree_set((arb_peer_id(), arb_peer_id()), 0..6),
        b_cur in prop::collection::btree_set(arb_peer_id(), 0..6),
        b_stale in prop::collection::btree_set(arb_peer_id(), 0..6),
        a_links in prop::collection::btree_set((arb_peer_id(), arb_peer_id()), 0..6),
        a_down in prop::collection::btree_set((arb_peer_id(), arb_peer_id()), 0..6),
        a_cur in prop::collection::btree_set(arb_peer_id(), 0..6),
        a_stale in prop::collection::btree_set(arb_peer_id(), 0..6),
    ) {
        let before = PartialTopology {
            links: b_links,
            down: b_down,
            current_observers: b_cur,
            stale_observers: b_stale,
            unobserved: BTreeSet::new(),
        };
        let after = PartialTopology {
            links: a_links,
            down: a_down,
            current_observers: a_cur,
            stale_observers: a_stale,
            unobserved: BTreeSet::new(),
        };

        // Reflexive diff is always empty.
        prop_assert!(changes(&before, &before).is_empty());

        let diff = changes(&before, &after);
        let up_before = before.reachable();
        let up_after = after.reachable();
        let gone: BTreeSet<String> = up_before.difference(&up_after).cloned().collect();

        prop_assert_eq!(
            diff.appeared,
            up_after.difference(&up_before).cloned().collect::<BTreeSet<_>>()
        );
        prop_assert!(diff.vanished.is_disjoint(&diff.lost_sight));
        let union_gone: BTreeSet<String> = diff.vanished.union(&diff.lost_sight).cloned().collect();
        prop_assert_eq!(union_gone, gone);
        prop_assert_eq!(
            diff.went_stale,
            after.stale_observers.difference(&before.stale_observers).cloned().collect::<BTreeSet<_>>()
        );
        prop_assert_eq!(
            diff.links_added,
            after.links.difference(&before.links).cloned().collect::<BTreeSet<_>>()
        );
        prop_assert_eq!(
            diff.links_lost,
            before.links.difference(&after.links).cloned().collect::<BTreeSet<_>>()
        );
    }
}

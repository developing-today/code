//! Property-based invariants for `id_sync::federation::slices::b23_routing_state`
//! (Refs #10251, #9110, #4406).
//!
//! Strictly additive integration test suite with zero fallible-aborting helpers.
//! Covers canonical `RouteObservation` encode/decode roundtrips and malformed
//! wire rejection, B32-gated `RoutingState::ingest` refusal guards, monotonic
//! replacement vs. superseded/conflict semantics, dynamic expiry/staleness/prune
//! accounting, static rollback mode, `validation_due` boundaries and `u64::MAX`
//! saturation, and `changes()` partition invariants.

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b23_routing_state::{
    Link, LinkStatus, OBSERVATION_DOMAIN, PartialTopology, PeerId, Refusal, RouteObservation,
    RoutingMode, RoutingPolicy, RoutingState, changes,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, SignerAuthorization, sign_envelope,
};
use proptest::prelude::*;

fn peer_name(idx: u8) -> String {
    format!("peer-{idx}")
}

fn event_id_from(tag: u8, salt: u8) -> [u8; 32] {
    let mut id = [0u8; 32];
    id[0] = if tag == 0 { 1 } else { tag };
    id[1] = salt;
    id
}

fn arb_link_status() -> impl Strategy<Value = LinkStatus> {
    prop_oneof![Just(LinkStatus::Reachable), Just(LinkStatus::Unreachable)]
}

fn arb_partial_topology() -> impl Strategy<Value = PartialTopology> {
    (
        prop::collection::btree_set((0u8..6, 0u8..6), 0..=8),
        prop::collection::btree_set((0u8..6, 0u8..6), 0..=8),
        prop::collection::btree_set(0u8..6, 0..=6),
        prop::collection::btree_set(0u8..6, 0..=6),
        prop::collection::btree_set(0u8..6, 0..=6),
    )
        .prop_map(|(links, down, current, stale, unobs)| PartialTopology {
            links: links
                .into_iter()
                .filter(|(a, b)| a != b)
                .map(|(a, b)| (peer_name(a), peer_name(b)))
                .collect(),
            down: down
                .into_iter()
                .filter(|(a, b)| a != b)
                .map(|(a, b)| (peer_name(a), peer_name(b)))
                .collect(),
            current_observers: current.into_iter().map(peer_name).collect(),
            stale_observers: stale.into_iter().map(peer_name).collect(),
            unobserved: unobs.into_iter().map(peer_name).collect(),
        })
}

fn make_gate(
    sk_a: &SigningKey,
    sk_b: &SigningKey,
    scopes: &[&str],
    max_age: u64,
    max_future_skew: u64,
) -> IngestGate {
    let scope_set: BTreeSet<String> = scopes.iter().map(|s| (*s).to_string()).collect();
    let signers = vec![
        SignerAuthorization {
            identity: "peer-a".to_string(),
            verifying_key: sk_a.verifying_key().to_bytes(),
            scopes: scope_set.clone(),
        },
        SignerAuthorization {
            identity: "peer-b".to_string(),
            verifying_key: sk_b.verifying_key().to_bytes(),
            scopes: scope_set,
        },
    ];
    IngestGate::new(
        signers,
        FreshnessWindow {
            max_age,
            max_future_skew,
        },
    )
}

fn push_wire_str(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(&u32::try_from(s.len()).unwrap_or(u32::MAX).to_be_bytes());
    out.extend_from_slice(s.as_bytes());
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_route_observation_encode_decode_roundtrip_and_helpers(
        observer_idx in 0u8..16,
        scope in "[a-z0-9_-]{1,16}",
        observed_at in any::<u64>(),
        expires_at in any::<u64>(),
        raw_links in prop::collection::btree_map(0u8..16, arb_link_status(), 0..=8),
    ) {
        let observer = peer_name(observer_idx);
        let links: BTreeMap<PeerId, LinkStatus> = raw_links
            .into_iter()
            .filter(|(idx, _)| *idx != observer_idx)
            .map(|(idx, st)| (peer_name(idx), st))
            .collect();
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
        prop_assert_eq!(decoded, Some(obs.clone()));

        prop_assert_eq!(obs.ttl(), expires_at.saturating_sub(observed_at));
        prop_assert!(obs.is_expired(expires_at));
        if expires_at > 0 {
            prop_assert!(!obs.is_expired(expires_at.saturating_sub(1)));
        }
        prop_assert_eq!(
            obs.reachable_count().saturating_add(obs.unreachable_count()),
            obs.links.len()
        );
    }

    #[test]
    fn prop_route_observation_decode_rejects_malformed_wire_forms(
        observer_idx in 0u8..8,
        observed_at in 1u64..10_000,
        ttl in 1u64..1_000,
        bad_tag in 3u8..=255u8,
        trunc_pct in 1usize..=100,
        trailing in prop::collection::vec(any::<u8>(), 1..=8),
    ) {
        let observer = peer_name(observer_idx);
        let other = peer_name(observer_idx.wrapping_add(1));
        let mut links = BTreeMap::new();
        links.insert(other.clone(), LinkStatus::Reachable);
        let obs = RouteObservation {
            observer: observer.clone(),
            scope: "fleet-1".to_string(),
            observed_at,
            expires_at: observed_at.saturating_add(ttl),
            links,
        };
        let encoded = obs.encode();

        // Wrong domain prefix.
        let mut bad_domain = encoded.clone();
        bad_domain[0] ^= 0xFF;
        prop_assert_eq!(RouteObservation::decode(&bad_domain), None);

        // Trailing bytes.
        let mut with_trailing = encoded.clone();
        with_trailing.extend_from_slice(&trailing);
        prop_assert_eq!(RouteObservation::decode(&with_trailing), None);

        // Truncated wire bytes.
        let cut = (encoded.len().saturating_mul(trunc_pct) / 100).clamp(1, encoded.len());
        let trunc_len = encoded.len().saturating_sub(cut);
        prop_assert_eq!(RouteObservation::decode(&encoded[..trunc_len]), None);

        // Self-link rejected.
        let mut self_links = BTreeMap::new();
        self_links.insert(observer.clone(), LinkStatus::Reachable);
        let self_obs = RouteObservation {
            observer: observer.clone(),
            scope: "fleet-1".to_string(),
            observed_at,
            expires_at: observed_at.saturating_add(ttl),
            links: self_links,
        };
        prop_assert_eq!(RouteObservation::decode(&self_obs.encode()), None);

        // Empty observer rejected.
        let empty_obs = RouteObservation {
            observer: String::new(),
            scope: "fleet-1".to_string(),
            observed_at,
            expires_at: observed_at.saturating_add(ttl),
            links: BTreeMap::new(),
        };
        prop_assert_eq!(RouteObservation::decode(&empty_obs.encode()), None);

        // Unknown link status tag rejected.
        let mut bad_status = encoded.clone();
        if let Some(last) = bad_status.last_mut() {
            *last = bad_tag;
        }
        prop_assert_eq!(RouteObservation::decode(&bad_status), None);

        // Unsorted peer links rejected ("peer-z" before "peer-a").
        let mut unsorted = OBSERVATION_DOMAIN.to_vec();
        push_wire_str(&mut unsorted, "observer-0");
        push_wire_str(&mut unsorted, "fleet-1");
        unsorted.extend_from_slice(&observed_at.to_be_bytes());
        unsorted.extend_from_slice(&observed_at.saturating_add(ttl).to_be_bytes());
        unsorted.extend_from_slice(&2u32.to_be_bytes());
        push_wire_str(&mut unsorted, "peer-z");
        unsorted.push(1);
        push_wire_str(&mut unsorted, "peer-a");
        unsorted.push(1);
        prop_assert_eq!(RouteObservation::decode(&unsorted), None);
    }

    #[test]
    fn prop_ingest_refusal_guards_on_poisoned_observations(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        now in 1_000u64..10_000,
        max_ttl in 10u64..500,
        extra_ttl in 1u64..500,
    ) {
        let sk_a = SigningKey::from_bytes(&seed_a);
        let sk_b = SigningKey::from_bytes(&seed_b);
        let gate = make_gate(&sk_a, &sk_b, &["fleet-1", "fleet-2"], 200, 20);
        let policy = RoutingPolicy {
            mode: RoutingMode::Dynamic,
            max_ttl,
            revalidate_after: 30,
            configured_peers: BTreeSet::new(),
            static_links: BTreeSet::new(),
        };
        let mut state = RoutingState::new("fleet-1".to_string(), gate, policy);

        // 1. Malformed payload.
        let env_malformed = sign_envelope(&sk_a, "peer-a", "fleet-1", b"not-an-obs", event_id_from(1, 1), now);
        prop_assert_eq!(
            state.ingest(IngressPath::Remote, &env_malformed, now),
            Err(Refusal::Malformed)
        );

        // 2. Observer mismatch (signed by peer-a, claims peer-b).
        let obs_wrong_observer = RouteObservation {
            observer: "peer-b".to_string(),
            scope: "fleet-1".to_string(),
            observed_at: now,
            expires_at: now.saturating_add(max_ttl),
            links: BTreeMap::new(),
        };
        let env_wrong_obs = sign_envelope(
            &sk_a,
            "peer-a",
            "fleet-1",
            &obs_wrong_observer.encode(),
            event_id_from(2, 1),
            now,
        );
        prop_assert_eq!(
            state.ingest(IngressPath::Internal, &env_wrong_obs, now),
            Err(Refusal::ObserverMismatch)
        );

        // 3. Scope mismatch (both envelope and observation in fleet-2, state is fleet-1).
        let obs_wrong_scope = RouteObservation {
            observer: "peer-a".to_string(),
            scope: "fleet-2".to_string(),
            observed_at: now,
            expires_at: now.saturating_add(max_ttl),
            links: BTreeMap::new(),
        };
        let env_wrong_scope = sign_envelope(
            &sk_a,
            "peer-a",
            "fleet-2",
            &obs_wrong_scope.encode(),
            event_id_from(3, 1),
            now,
        );
        prop_assert_eq!(
            state.ingest(IngressPath::Remote, &env_wrong_scope, now),
            Err(Refusal::ScopeMismatch)
        );

        // 4. Time mismatch (observed_at != envelope.issued_at).
        let obs_wrong_time = RouteObservation {
            observer: "peer-a".to_string(),
            scope: "fleet-1".to_string(),
            observed_at: now.saturating_sub(1),
            expires_at: now.saturating_add(max_ttl),
            links: BTreeMap::new(),
        };
        let env_wrong_time = sign_envelope(
            &sk_a,
            "peer-a",
            "fleet-1",
            &obs_wrong_time.encode(),
            event_id_from(4, 1),
            now,
        );
        prop_assert_eq!(
            state.ingest(IngressPath::Remote, &env_wrong_time, now),
            Err(Refusal::TimeMismatch)
        );

        // 5. BadExpiry (expires_at <= observed_at).
        let obs_bad_exp = RouteObservation {
            observer: "peer-a".to_string(),
            scope: "fleet-1".to_string(),
            observed_at: now,
            expires_at: now,
            links: BTreeMap::new(),
        };
        let env_bad_exp = sign_envelope(
            &sk_a,
            "peer-a",
            "fleet-1",
            &obs_bad_exp.encode(),
            event_id_from(5, 1),
            now,
        );
        prop_assert_eq!(
            state.ingest(IngressPath::Remote, &env_bad_exp, now),
            Err(Refusal::BadExpiry)
        );

        // 6. TtlTooLong (expires_at - observed_at > max_ttl).
        let obs_too_long = RouteObservation {
            observer: "peer-a".to_string(),
            scope: "fleet-1".to_string(),
            observed_at: now,
            expires_at: now.saturating_add(max_ttl).saturating_add(extra_ttl),
            links: BTreeMap::new(),
        };
        let env_too_long = sign_envelope(
            &sk_a,
            "peer-a",
            "fleet-1",
            &obs_too_long.encode(),
            event_id_from(6, 1),
            now,
        );
        prop_assert_eq!(
            state.ingest(IngressPath::Remote, &env_too_long, now),
            Err(Refusal::TtlTooLong)
        );

        // 7. Gate rejection (unknown signer).
        let env_unknown = sign_envelope(
            &sk_a,
            "peer-unknown",
            "fleet-1",
            &obs_bad_exp.encode(),
            event_id_from(7, 1),
            now,
        );
        prop_assert!(matches!(
            state.ingest(IngressPath::Remote, &env_unknown, now),
            Err(Refusal::Gate(_))
        ));

        prop_assert_eq!(state.held_observation_count(), 0);
    }

    #[test]
    fn prop_ingest_monotonic_replacement_superseded_and_conflict(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        t1 in 1_000u64..10_000,
        step in 1u64..50,
        ttl in 20u64..200,
    ) {
        let sk_a = SigningKey::from_bytes(&seed_a);
        let sk_b = SigningKey::from_bytes(&seed_b);
        let gate = make_gate(&sk_a, &sk_b, &["fleet-1"], 500, 50);
        let policy = RoutingPolicy {
            mode: RoutingMode::Dynamic,
            max_ttl: 300,
            revalidate_after: 30,
            configured_peers: BTreeSet::new(),
            static_links: BTreeSet::new(),
        };
        let mut state = RoutingState::new("fleet-1".to_string(), gate, policy);

        let mut links1 = BTreeMap::new();
        links1.insert("peer-b".to_string(), LinkStatus::Reachable);
        let obs1 = RouteObservation {
            observer: "peer-a".to_string(),
            scope: "fleet-1".to_string(),
            observed_at: t1,
            expires_at: t1.saturating_add(ttl),
            links: links1,
        };
        let env1 = sign_envelope(&sk_a, "peer-a", "fleet-1", &obs1.encode(), event_id_from(10, 1), t1);
        prop_assert_eq!(state.ingest(IngressPath::Remote, &env1, t1), Ok(()));
        prop_assert_eq!(state.observation("peer-a"), Some(&obs1));

        // Newer observation replaces older one.
        let t2 = t1.saturating_add(step);
        let mut links2 = BTreeMap::new();
        links2.insert("peer-b".to_string(), LinkStatus::Unreachable);
        let obs2 = RouteObservation {
            observer: "peer-a".to_string(),
            scope: "fleet-1".to_string(),
            observed_at: t2,
            expires_at: t2.saturating_add(ttl),
            links: links2,
        };
        let env2 = sign_envelope(&sk_a, "peer-a", "fleet-1", &obs2.encode(), event_id_from(10, 2), t2);
        prop_assert_eq!(state.ingest(IngressPath::Remote, &env2, t2), Ok(()));
        prop_assert_eq!(state.observation("peer-a"), Some(&obs2));
        prop_assert_eq!(state.held_observation_count(), 1);

        // Older observation with fresh event_id -> Superseded.
        let env_old = sign_envelope(&sk_a, "peer-a", "fleet-1", &obs1.encode(), event_id_from(10, 3), t1);
        prop_assert_eq!(
            state.ingest(IngressPath::Remote, &env_old, t2),
            Err(Refusal::Superseded)
        );
        prop_assert_eq!(state.observation("peer-a"), Some(&obs2));

        // Identical observation at same timestamp with fresh event_id -> Superseded.
        let env_dup = sign_envelope(&sk_a, "peer-a", "fleet-1", &obs2.encode(), event_id_from(10, 4), t2);
        prop_assert_eq!(
            state.ingest(IngressPath::Remote, &env_dup, t2),
            Err(Refusal::Superseded)
        );

        // Conflicting observation at exact same timestamp with different links -> Conflict.
        let mut links_conflict = BTreeMap::new();
        links_conflict.insert("peer-b".to_string(), LinkStatus::Reachable);
        let obs_conflict = RouteObservation {
            observer: "peer-a".to_string(),
            scope: "fleet-1".to_string(),
            observed_at: t2,
            expires_at: t2.saturating_add(ttl),
            links: links_conflict,
        };
        let env_conflict = sign_envelope(
            &sk_a,
            "peer-a",
            "fleet-1",
            &obs_conflict.encode(),
            event_id_from(10, 5),
            t2,
        );
        prop_assert_eq!(
            state.ingest(IngressPath::Remote, &env_conflict, t2),
            Err(Refusal::Conflict)
        );
        prop_assert_eq!(state.observation("peer-a"), Some(&obs2));
    }

    #[test]
    fn prop_dynamic_topology_expiry_staleness_and_prune_accounting(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        t0 in 1_000u64..10_000,
        ttl_a in 10u64..100,
        extra_b in 1u64..100,
    ) {
        let sk_a = SigningKey::from_bytes(&seed_a);
        let sk_b = SigningKey::from_bytes(&seed_b);
        let ttl_b = ttl_a.saturating_add(extra_b);
        let gate = make_gate(&sk_a, &sk_b, &["fleet-1"], 500, 20);
        let configured: BTreeSet<PeerId> = ["peer-a", "peer-b", "peer-c"]
            .into_iter()
            .map(String::from)
            .collect();
        let policy = RoutingPolicy {
            mode: RoutingMode::Dynamic,
            max_ttl: ttl_b,
            revalidate_after: 5,
            configured_peers: configured,
            static_links: BTreeSet::new(),
        };
        let mut state = RoutingState::new("fleet-1".to_string(), gate, policy);

        let mut links_a = BTreeMap::new();
        links_a.insert("peer-b".to_string(), LinkStatus::Reachable);
        let obs_a = RouteObservation {
            observer: "peer-a".to_string(),
            scope: "fleet-1".to_string(),
            observed_at: t0,
            expires_at: t0.saturating_add(ttl_a),
            links: links_a,
        };
        let mut links_b = BTreeMap::new();
        links_b.insert("peer-c".to_string(), LinkStatus::Unreachable);
        let obs_b = RouteObservation {
            observer: "peer-b".to_string(),
            scope: "fleet-1".to_string(),
            observed_at: t0,
            expires_at: t0.saturating_add(ttl_b),
            links: links_b,
        };
        let env_a = sign_envelope(&sk_a, "peer-a", "fleet-1", &obs_a.encode(), event_id_from(20, 1), t0);
        let env_b = sign_envelope(&sk_b, "peer-b", "fleet-1", &obs_b.encode(), event_id_from(20, 2), t0);
        prop_assert_eq!(state.ingest(IngressPath::Remote, &env_a, t0), Ok(()));
        prop_assert_eq!(state.ingest(IngressPath::Remote, &env_b, t0), Ok(()));

        // While both are fresh.
        let topo_fresh = state.topology(t0);
        prop_assert_eq!(topo_fresh.current_observers.len(), 2);
        prop_assert!(topo_fresh.stale_observers.is_empty());
        prop_assert!(topo_fresh.unobserved.is_empty());
        prop_assert!(!topo_fresh.has_gaps());
        prop_assert_eq!(state.stale_observation_count(t0), 0);

        // At exact expiry of peer-a (still before peer-b expiry).
        let t_mid = t0.saturating_add(ttl_a);
        let topo_mid = state.topology(t_mid);
        prop_assert!(topo_mid.stale_observers.contains("peer-a"));
        prop_assert!(topo_mid.current_observers.contains("peer-b"));
        prop_assert!(topo_mid.unobserved.contains("peer-a"));
        prop_assert!(topo_mid.has_gaps());
        prop_assert_eq!(state.stale_observation_count(t_mid), 1);

        // Prune removes exactly peer-a and is idempotent at t_mid.
        prop_assert_eq!(state.prune(t_mid), 1);
        prop_assert_eq!(state.held_observation_count(), 1);
        prop_assert!(state.observation("peer-a").is_none());
        prop_assert!(state.observation("peer-b").is_some());
        prop_assert_eq!(state.prune(t_mid), 0);
    }

    #[test]
    fn prop_static_mode_rollback_ignores_dynamic_and_clears_validation_due(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        t0 in 1_000u64..10_000,
        ttl in 10u64..100,
    ) {
        let sk_a = SigningKey::from_bytes(&seed_a);
        let sk_b = SigningKey::from_bytes(&seed_b);
        let gate = make_gate(&sk_a, &sk_b, &["fleet-1"], 500, 20);
        let mut static_links: BTreeSet<Link> = BTreeSet::new();
        static_links.insert(("peer-a".to_string(), "peer-c".to_string()));
        let configured: BTreeSet<PeerId> = ["peer-a", "peer-b", "peer-c"]
            .into_iter()
            .map(String::from)
            .collect();
        let policy = RoutingPolicy {
            mode: RoutingMode::Dynamic,
            max_ttl: ttl,
            revalidate_after: 5,
            configured_peers: configured,
            static_links: static_links.clone(),
        };
        let mut state = RoutingState::new("fleet-1".to_string(), gate, policy);

        let mut links_a = BTreeMap::new();
        links_a.insert("peer-b".to_string(), LinkStatus::Reachable);
        let obs_a = RouteObservation {
            observer: "peer-a".to_string(),
            scope: "fleet-1".to_string(),
            observed_at: t0,
            expires_at: t0.saturating_add(ttl),
            links: links_a,
        };
        let env_a = sign_envelope(&sk_a, "peer-a", "fleet-1", &obs_a.encode(), event_id_from(30, 1), t0);
        prop_assert_eq!(state.ingest(IngressPath::Remote, &env_a, t0), Ok(()));

        // Switch to Static rollback mode.
        state.set_mode(RoutingMode::Static);
        prop_assert_eq!(state.mode(), RoutingMode::Static);
        let topo_static = state.topology(t0);
        prop_assert_eq!(topo_static.links, static_links);
        prop_assert!(topo_static.down.is_empty());
        prop_assert!(topo_static.current_observers.is_empty());
        prop_assert!(topo_static.stale_observers.is_empty());
        prop_assert!(topo_static.unobserved.contains("peer-b"));
        prop_assert!(!topo_static.unobserved.contains("peer-a"));
        prop_assert!(!topo_static.unobserved.contains("peer-c"));
        prop_assert!(state.validation_due(t0).is_empty());

        // Dynamic entries still prune while in Static mode.
        prop_assert_eq!(state.prune(t0.saturating_add(ttl)), 1);
        prop_assert_eq!(state.held_observation_count(), 0);
    }

    #[test]
    fn prop_validation_due_boundaries_and_u64_max_saturation(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        t0 in 1_000u64..10_000,
        revalidate_after in 2u64..100,
        ttl_extra in 1u64..100,
    ) {
        let sk_a = SigningKey::from_bytes(&seed_a);
        let sk_b = SigningKey::from_bytes(&seed_b);
        let ttl = revalidate_after.saturating_add(ttl_extra);
        let gate = make_gate(&sk_a, &sk_b, &["fleet-1"], 500, 20);
        let configured: BTreeSet<PeerId> = ["peer-a", "peer-c"]
            .into_iter()
            .map(String::from)
            .collect();
        let policy = RoutingPolicy {
            mode: RoutingMode::Dynamic,
            max_ttl: ttl,
            revalidate_after,
            configured_peers: configured,
            static_links: BTreeSet::new(),
        };
        let mut state = RoutingState::new("fleet-1".to_string(), gate, policy);

        let obs_a = RouteObservation {
            observer: "peer-a".to_string(),
            scope: "fleet-1".to_string(),
            observed_at: t0,
            expires_at: t0.saturating_add(ttl),
            links: BTreeMap::new(),
        };
        let env_a = sign_envelope(&sk_a, "peer-a", "fleet-1", &obs_a.encode(), event_id_from(40, 1), t0);
        prop_assert_eq!(state.ingest(IngressPath::Remote, &env_a, t0), Ok(()));

        // Before revalidation deadline: only unobserved peer-c is due.
        let before_due = state.validation_due(t0.saturating_add(revalidate_after).saturating_sub(1));
        prop_assert!(!before_due.contains("peer-a"));
        prop_assert!(before_due.contains("peer-c"));

        // At exact revalidation deadline: peer-a becomes due.
        let at_due = state.validation_due(t0.saturating_add(revalidate_after));
        prop_assert!(at_due.contains("peer-a"));
        prop_assert!(at_due.contains("peer-c"));

        // Saturating addition near u64::MAX does not wrap around and falsely mark peer due.
        let gate_sat = make_gate(&sk_a, &sk_b, &["fleet-1"], 500, 20);
        let configured_sat: BTreeSet<PeerId> = ["peer-a"].into_iter().map(String::from).collect();
        let policy_sat = RoutingPolicy {
            mode: RoutingMode::Dynamic,
            max_ttl: 100,
            revalidate_after: u64::MAX,
            configured_peers: configured_sat,
            static_links: BTreeSet::new(),
        };
        let mut state_sat = RoutingState::new("fleet-1".to_string(), gate_sat, policy_sat);
        let obs_sat = RouteObservation {
            observer: "peer-a".to_string(),
            scope: "fleet-1".to_string(),
            observed_at: t0,
            expires_at: t0.saturating_add(50),
            links: BTreeMap::new(),
        };
        let env_sat = sign_envelope(&sk_a, "peer-a", "fleet-1", &obs_sat.encode(), event_id_from(40, 2), t0);
        prop_assert_eq!(state_sat.ingest(IngressPath::Remote, &env_sat, t0), Ok(()));
        prop_assert!(!state_sat.validation_due(t0.saturating_add(49)).contains("peer-a"));
        prop_assert!(state_sat.validation_due(t0.saturating_add(50)).contains("peer-a"));
    }

    #[test]
    fn prop_topology_changes_partition_and_symmetry_invariants(
        before in arb_partial_topology(),
        after in arb_partial_topology(),
    ) {
        prop_assert!(changes(&before, &before).is_empty());

        let diff = changes(&before, &after);
        let up_before = before.reachable();
        let up_after = after.reachable();
        let expected_appeared: BTreeSet<PeerId> = up_after.difference(&up_before).cloned().collect();
        let expected_gone: BTreeSet<PeerId> = up_before.difference(&up_after).cloned().collect();

        prop_assert_eq!(&diff.appeared, &expected_appeared);
        prop_assert!(diff.vanished.is_disjoint(&diff.lost_sight));
        let union_gone: BTreeSet<PeerId> = diff.vanished.union(&diff.lost_sight).cloned().collect();
        prop_assert_eq!(union_gone, expected_gone);

        let reported_down: BTreeSet<&PeerId> = after.down.iter().map(|(_, p)| p).collect();
        for p in &diff.vanished {
            prop_assert!(reported_down.contains(p));
        }
        for p in &diff.lost_sight {
            prop_assert!(!reported_down.contains(p));
        }

        let expected_added: BTreeSet<Link> = after.links.difference(&before.links).cloned().collect();
        let expected_lost: BTreeSet<Link> = before.links.difference(&after.links).cloned().collect();
        let expected_stale: BTreeSet<PeerId> = after
            .stale_observers
            .difference(&before.stale_observers)
            .cloned()
            .collect();
        prop_assert_eq!(diff.links_added, expected_added);
        prop_assert_eq!(diff.links_lost, expected_lost);
        prop_assert_eq!(diff.went_stale, expected_stale);
    }
}

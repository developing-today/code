//! Property-based audit suite for `id-sync` slice B23 (`b23_routing_state`).
//!
//! Covers `RouteObservation` canonical encode/decode round-trips and malformed
//! rejection, `RoutingState::ingest` validation and supersede/conflict rules,
//! `topology`/`validation_due`/`prune`/`RoutingMode::Static` invariants, and
//! `changes` set-algebra partitioning of `appeared`, `vanished`, and
//! `lost_sight` (Refs #10251).

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b23_routing_state::{
    Link, LinkStatus, PartialTopology, Refusal, RouteObservation, RoutingMode, RoutingPolicy,
    RoutingState, changes,
};
use id_sync::federation::slices::b32_ingest_gate::{
    EventId, FreshnessWindow, IngestGate, IngressPath, SignerAuthorization, sign_envelope,
};
use proptest::prelude::*;

const SCOPE: &str = "fleet-scope";
const OTHER_SCOPE: &str = "other-scope";
const WIDE: FreshnessWindow = FreshnessWindow {
    max_age: 1_000_000,
    max_future_skew: 60,
};

fn peer_name(idx: u8) -> String {
    format!("peer-{idx:02}")
}

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn ev_id(n: u32) -> EventId {
    let mut id = [0_u8; 32];
    id[..4].copy_from_slice(&n.wrapping_mul(0x9E37_79B9).to_be_bytes());
    id[4..8].copy_from_slice(&n.to_be_bytes());
    id[31] = 0x23;
    id
}

fn make_gate() -> IngestGate {
    let signers: Vec<SignerAuthorization> = (1_u8..=4)
        .map(|i| SignerAuthorization {
            identity: peer_name(i),
            verifying_key: signing_key(10 + i).verifying_key().to_bytes(),
            scopes: [SCOPE.to_owned(), OTHER_SCOPE.to_owned()]
                .into_iter()
                .collect(),
        })
        .collect();
    IngestGate::new(signers, WIDE)
}

fn arb_link_status() -> impl Strategy<Value = LinkStatus> {
    prop_oneof![Just(LinkStatus::Reachable), Just(LinkStatus::Unreachable)]
}

fn arb_partial_topology() -> impl Strategy<Value = PartialTopology> {
    let arb_link = (1_u8..7, 1_u8..7)
        .prop_filter("distinct endpoints", |(a, b)| a != b)
        .prop_map(|(a, b)| (peer_name(a), peer_name(b)));
    let arb_peers = prop::collection::btree_set((1_u8..7).prop_map(peer_name), 0..5);
    (
        prop::collection::btree_set(arb_link.clone(), 0..6),
        prop::collection::btree_set(arb_link, 0..6),
        arb_peers.clone(),
        arb_peers.clone(),
        arb_peers,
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

proptest! {
    #[test]
    fn prop_route_observation_encode_decode_roundtrip_and_rejections(
        obs_idx in 1_u8..6,
        link_entries in prop::collection::btree_map(1_u8..8, arb_link_status(), 0..6),
        observed_at in 0_u64..10_000,
        ttl in 0_u64..5_000,
        now in 0_u64..20_000,
    ) {
        let observer = peer_name(obs_idx);
        let links: BTreeMap<String, LinkStatus> = link_entries
            .into_iter()
            .filter(|(p, _)| *p != obs_idx)
            .map(|(p, st)| (peer_name(p), st))
            .collect();
        let obs = RouteObservation {
            observer: observer.clone(),
            scope: SCOPE.to_owned(),
            observed_at,
            expires_at: observed_at.saturating_add(ttl),
            links,
        };

        prop_assert_eq!(obs.ttl(), obs.expires_at.saturating_sub(obs.observed_at));
        prop_assert_eq!(obs.is_expired(now), now >= obs.expires_at);
        prop_assert_eq!(obs.reachable_count() + obs.unreachable_count(), obs.links.len());

        let encoded = obs.encode();
        prop_assert_eq!(RouteObservation::decode(&encoded), Some(obs.clone()));

        // Trailing byte must be rejected.
        let mut with_trailing = encoded.clone();
        with_trailing.push(0xFF);
        prop_assert_eq!(RouteObservation::decode(&with_trailing), None);

        // Corrupted domain prefix must be rejected.
        let mut bad_domain = encoded.clone();
        bad_domain[0] ^= 0x01;
        prop_assert_eq!(RouteObservation::decode(&bad_domain), None);

        // Truncated payload must be rejected.
        if encoded.len() > 1 {
            prop_assert_eq!(RouteObservation::decode(&encoded[..encoded.len() - 1]), None);
        }

        // Self-link must be rejected by decode.
        let mut self_obs = obs.clone();
        self_obs.links.insert(observer, LinkStatus::Reachable);
        prop_assert_eq!(RouteObservation::decode(&self_obs.encode()), None);

        // Empty observer must be rejected by decode.
        let mut empty_obs = obs;
        empty_obs.observer = String::new();
        prop_assert_eq!(RouteObservation::decode(&empty_obs.encode()), None);
    }

    #[test]
    fn prop_routing_state_ingest_validation_and_supersede_rules(
        observed_at in 1_000_u64..5_000,
        max_ttl in 50_u64..300,
        valid_ttl in 1_u64..50,
    ) {
        let policy = RoutingPolicy {
            mode: RoutingMode::Dynamic,
            max_ttl,
            revalidate_after: 30,
            configured_peers: [peer_name(1), peer_name(2)].into_iter().collect(),
            static_links: BTreeSet::new(),
        };
        let mut state = RoutingState::new(SCOPE.to_owned(), make_gate(), policy);
        let key1 = signing_key(11);

        // 1. Observer mismatch refused.
        let bad_obs = RouteObservation {
            observer: peer_name(2),
            scope: SCOPE.to_owned(),
            observed_at,
            expires_at: observed_at + valid_ttl,
            links: BTreeMap::new(),
        };
        let env_bad_obs = sign_envelope(&key1, &peer_name(1), SCOPE, &bad_obs.encode(), ev_id(1), observed_at);
        prop_assert_eq!(
            state.ingest(IngressPath::Internal, &env_bad_obs, observed_at),
            Err(Refusal::ObserverMismatch)
        );

        // 2. Scope mismatch refused.
        let bad_scope = RouteObservation {
            observer: peer_name(1),
            scope: OTHER_SCOPE.to_owned(),
            observed_at,
            expires_at: observed_at + valid_ttl,
            links: BTreeMap::new(),
        };
        let env_bad_scope = sign_envelope(&key1, &peer_name(1), OTHER_SCOPE, &bad_scope.encode(), ev_id(2), observed_at);
        prop_assert_eq!(
            state.ingest(IngressPath::Internal, &env_bad_scope, observed_at),
            Err(Refusal::ScopeMismatch)
        );

        // 3. Time mismatch refused.
        let bad_time = RouteObservation {
            observer: peer_name(1),
            scope: SCOPE.to_owned(),
            observed_at: observed_at + 1,
            expires_at: observed_at + 1 + valid_ttl,
            links: BTreeMap::new(),
        };
        let env_bad_time = sign_envelope(&key1, &peer_name(1), SCOPE, &bad_time.encode(), ev_id(3), observed_at);
        prop_assert_eq!(
            state.ingest(IngressPath::Internal, &env_bad_time, observed_at),
            Err(Refusal::TimeMismatch)
        );

        // 4. BadExpiry (expires_at <= observed_at) refused.
        let bad_exp = RouteObservation {
            observer: peer_name(1),
            scope: SCOPE.to_owned(),
            observed_at,
            expires_at: observed_at,
            links: BTreeMap::new(),
        };
        let env_bad_exp = sign_envelope(&key1, &peer_name(1), SCOPE, &bad_exp.encode(), ev_id(4), observed_at);
        prop_assert_eq!(
            state.ingest(IngressPath::Internal, &env_bad_exp, observed_at),
            Err(Refusal::BadExpiry)
        );

        // 5. TtlTooLong refused.
        let too_long = RouteObservation {
            observer: peer_name(1),
            scope: SCOPE.to_owned(),
            observed_at,
            expires_at: observed_at + max_ttl + 1,
            links: BTreeMap::new(),
        };
        let env_long = sign_envelope(&key1, &peer_name(1), SCOPE, &too_long.encode(), ev_id(5), observed_at);
        prop_assert_eq!(
            state.ingest(IngressPath::Internal, &env_long, observed_at),
            Err(Refusal::TtlTooLong)
        );

        // 6. Valid observation admitted.
        let mut links1 = BTreeMap::new();
        links1.insert(peer_name(2), LinkStatus::Reachable);
        let good = RouteObservation {
            observer: peer_name(1),
            scope: SCOPE.to_owned(),
            observed_at: observed_at + 10,
            expires_at: observed_at + 10 + valid_ttl,
            links: links1,
        };
        let env_good = sign_envelope(&key1, &peer_name(1), SCOPE, &good.encode(), ev_id(6), observed_at + 10);
        prop_assert_eq!(
            state.ingest(IngressPath::Internal, &env_good, observed_at + 10),
            Ok(())
        );
        prop_assert_eq!(state.held_observation_count(), 1);
        prop_assert_eq!(state.observation(&peer_name(1)), Some(&good));

        // 7. Older observation refused as Superseded.
        let older = RouteObservation {
            observer: peer_name(1),
            scope: SCOPE.to_owned(),
            observed_at,
            expires_at: observed_at + valid_ttl,
            links: BTreeMap::new(),
        };
        let env_older = sign_envelope(&key1, &peer_name(1), SCOPE, &older.encode(), ev_id(7), observed_at);
        prop_assert_eq!(
            state.ingest(IngressPath::Internal, &env_older, observed_at + 10),
            Err(Refusal::Superseded)
        );

        // 8. Different observation at same observed_at refused as Conflict.
        let conflict = RouteObservation {
            observer: peer_name(1),
            scope: SCOPE.to_owned(),
            observed_at: observed_at + 10,
            expires_at: observed_at + 10 + valid_ttl,
            links: BTreeMap::new(),
        };
        let env_conflict = sign_envelope(&key1, &peer_name(1), SCOPE, &conflict.encode(), ev_id(8), observed_at + 10);
        prop_assert_eq!(
            state.ingest(IngressPath::Internal, &env_conflict, observed_at + 10),
            Err(Refusal::Conflict)
        );
    }

    #[test]
    fn prop_topology_validation_due_prune_and_static_mode(
        t0 in 1_000_u64..3_000,
        ttl1 in 20_u64..100,
        ttl2 in 20_u64..100,
        reval in 10_u64..60,
        probe_offset in 0_u64..150,
    ) {
        let configured: BTreeSet<String> = [peer_name(1), peer_name(2), peer_name(3)]
            .into_iter()
            .collect();
        let static_links: BTreeSet<Link> = [(peer_name(1), peer_name(3))].into_iter().collect();
        let policy = RoutingPolicy {
            mode: RoutingMode::Dynamic,
            max_ttl: 200,
            revalidate_after: reval,
            configured_peers: configured.clone(),
            static_links: static_links.clone(),
        };
        let mut state = RoutingState::new(SCOPE.to_owned(), make_gate(), policy);

        let mut links1 = BTreeMap::new();
        links1.insert(peer_name(2), LinkStatus::Reachable);
        let obs1 = RouteObservation {
            observer: peer_name(1),
            scope: SCOPE.to_owned(),
            observed_at: t0,
            expires_at: t0 + ttl1,
            links: links1,
        };
        let env1 = sign_envelope(&signing_key(11), &peer_name(1), SCOPE, &obs1.encode(), ev_id(10), t0);
        prop_assert!(state.ingest(IngressPath::Internal, &env1, t0).is_ok());

        let obs2 = RouteObservation {
            observer: peer_name(2),
            scope: SCOPE.to_owned(),
            observed_at: t0,
            expires_at: t0 + ttl2,
            links: BTreeMap::new(),
        };
        let env2 = sign_envelope(&signing_key(12), &peer_name(2), SCOPE, &obs2.encode(), ev_id(11), t0);
        prop_assert!(state.ingest(IngressPath::Internal, &env2, t0).is_ok());

        let now = t0 + probe_offset;
        let topo = state.topology(now);
        prop_assert!(topo.current_observers.is_disjoint(&topo.stale_observers));
        prop_assert_eq!(
            topo.current_observers.len() + topo.stale_observers.len(),
            state.held_observation_count()
        );
        prop_assert_eq!(state.stale_observation_count(now), topo.stale_observers.len());
        prop_assert_eq!(
            topo.has_gaps(),
            !topo.stale_observers.is_empty() || !topo.unobserved.is_empty()
        );

        // peer-03 has no observation, so it is always due in Dynamic mode.
        let due = state.validation_due(now);
        prop_assert!(due.is_subset(&configured));
        prop_assert!(due.contains(&peer_name(3)));
        prop_assert_eq!(due.contains(&peer_name(1)), probe_offset >= ttl1 || probe_offset >= reval);
        prop_assert_eq!(due.contains(&peer_name(2)), probe_offset >= ttl2 || probe_offset >= reval);

        // Static mode uses static_links and validates nothing.
        state.set_mode(RoutingMode::Static);
        prop_assert_eq!(state.mode(), RoutingMode::Static);
        prop_assert!(state.validation_due(now).is_empty());
        prop_assert_eq!(state.topology(now).links, static_links);

        // Pruning drops exactly the stale observations.
        let expected_pruned = state.stale_observation_count(now);
        let pruned = state.prune(now);
        prop_assert_eq!(pruned, expected_pruned);
        prop_assert_eq!(state.stale_observation_count(now), 0);
    }

    #[test]
    fn prop_topology_changes_set_algebra_invariants(
        before in arb_partial_topology(),
        after in arb_partial_topology(),
    ) {
        prop_assert!(changes(&before, &before).is_empty());

        let diff = changes(&before, &after);
        let up_before = before.reachable();
        let up_after = after.reachable();

        prop_assert!(diff.appeared.is_disjoint(&diff.vanished));
        prop_assert!(diff.appeared.is_disjoint(&diff.lost_sight));
        prop_assert!(diff.vanished.is_disjoint(&diff.lost_sight));

        let expected_appeared: BTreeSet<String> = up_after.difference(&up_before).cloned().collect();
        prop_assert_eq!(&diff.appeared, &expected_appeared);

        let gone: BTreeSet<String> = up_before.difference(&up_after).cloned().collect();
        let vanished_union_lost: BTreeSet<String> =
            diff.vanished.union(&diff.lost_sight).cloned().collect();
        prop_assert_eq!(vanished_union_lost, gone);

        let down_targets: BTreeSet<&String> = after.down.iter().map(|(_, p)| p).collect();
        for p in &diff.vanished {
            prop_assert!(down_targets.contains(p));
        }
        for p in &diff.lost_sight {
            prop_assert!(!down_targets.contains(p));
        }

        let expected_added: BTreeSet<Link> = after.links.difference(&before.links).cloned().collect();
        let expected_lost: BTreeSet<Link> = before.links.difference(&after.links).cloned().collect();
        let expected_stale: BTreeSet<String> = after
            .stale_observers
            .difference(&before.stale_observers)
            .cloned()
            .collect();
        prop_assert_eq!(diff.links_added, expected_added);
        prop_assert_eq!(diff.links_lost, expected_lost);
        prop_assert_eq!(diff.went_stale, expected_stale);
    }
}

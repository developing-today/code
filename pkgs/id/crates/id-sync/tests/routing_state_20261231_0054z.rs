//! Integration tests for `id_sync::federation::slices::b23_routing_state`
//! (`RouteObservation`, `PartialTopology`, `changes`, and `RoutingState`, Refs #10251).

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b23_routing_state::{
    LinkStatus, OBSERVATION_DOMAIN, PartialTopology, RouteObservation, RoutingMode, RoutingPolicy,
    RoutingState, TopologyChange, changes,
};
use id_sync::federation::slices::b32_ingest_gate::{FreshnessWindow, IngestGate};

fn set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

fn push_str(out: &mut Vec<u8>, value: &str) {
    out.extend_from_slice(&(value.len() as u32).to_be_bytes());
    out.extend_from_slice(value.as_bytes());
}

#[test]
fn route_observation_codec_round_trips_and_rejects_malformed_payloads() {
    let mut links = BTreeMap::new();
    links.insert("peer-b".to_owned(), LinkStatus::Reachable);
    links.insert("peer-c".to_owned(), LinkStatus::Unreachable);
    let obs = RouteObservation {
        observer: "peer-a".to_owned(),
        scope: "prod-west".to_owned(),
        observed_at: 1_000,
        expires_at: 1_120,
        links,
    };

    assert_eq!(obs.ttl(), 120);
    assert!(!obs.is_expired(1_119));
    assert!(obs.is_expired(1_120));
    assert_eq!(obs.reachable_count(), 1);
    assert_eq!(obs.unreachable_count(), 1);

    let encoded = obs.encode();
    assert_eq!(RouteObservation::decode(&encoded), Some(obs.clone()));

    // Trailing bytes are rejected.
    let mut with_trailing = encoded.clone();
    with_trailing.push(0);
    assert_eq!(RouteObservation::decode(&with_trailing), None);

    // Wrong domain prefix is rejected.
    let mut bad_domain = encoded.clone();
    bad_domain[0] ^= 0xff;
    assert_eq!(RouteObservation::decode(&bad_domain), None);

    // Empty observer is rejected.
    let empty_obs = RouteObservation {
        observer: String::new(),
        scope: "prod-west".to_owned(),
        observed_at: 10,
        expires_at: 20,
        links: BTreeMap::new(),
    };
    assert_eq!(RouteObservation::decode(&empty_obs.encode()), None);

    // Self-link (peer == observer) is rejected.
    let mut self_links = BTreeMap::new();
    self_links.insert("peer-a".to_owned(), LinkStatus::Reachable);
    let self_obs = RouteObservation {
        observer: "peer-a".to_owned(),
        scope: "prod-west".to_owned(),
        observed_at: 10,
        expires_at: 20,
        links: self_links,
    };
    assert_eq!(RouteObservation::decode(&self_obs.encode()), None);

    // Unsorted peers and unknown status tag are rejected.
    let mut unsorted = OBSERVATION_DOMAIN.to_vec();
    push_str(&mut unsorted, "peer-a");
    push_str(&mut unsorted, "prod-west");
    unsorted.extend_from_slice(&10_u64.to_be_bytes());
    unsorted.extend_from_slice(&20_u64.to_be_bytes());
    unsorted.extend_from_slice(&2_u32.to_be_bytes());
    push_str(&mut unsorted, "peer-z");
    unsorted.push(1);
    push_str(&mut unsorted, "peer-b");
    unsorted.push(1);
    assert_eq!(RouteObservation::decode(&unsorted), None);

    let mut bad_status = OBSERVATION_DOMAIN.to_vec();
    push_str(&mut bad_status, "peer-a");
    push_str(&mut bad_status, "prod-west");
    bad_status.extend_from_slice(&10_u64.to_be_bytes());
    bad_status.extend_from_slice(&20_u64.to_be_bytes());
    bad_status.extend_from_slice(&1_u32.to_be_bytes());
    push_str(&mut bad_status, "peer-b");
    bad_status.push(99);
    assert_eq!(RouteObservation::decode(&bad_status), None);
}

#[test]
fn topology_changes_distinguishes_appeared_vanished_lost_sight_and_went_stale() {
    let before = PartialTopology {
        links: [
            ("obs-1".to_owned(), "peer-down".to_owned()),
            ("obs-2".to_owned(), "peer-silent".to_owned()),
        ]
        .into_iter()
        .collect(),
        down: BTreeSet::new(),
        current_observers: set(&["obs-1", "obs-2"]),
        stale_observers: BTreeSet::new(),
        unobserved: BTreeSet::new(),
    };
    assert!(!before.has_gaps());
    assert!(changes(&before, &before).is_empty());

    let after = PartialTopology {
        links: [("obs-1".to_owned(), "peer-new".to_owned())]
            .into_iter()
            .collect(),
        down: [("obs-1".to_owned(), "peer-down".to_owned())]
            .into_iter()
            .collect(),
        current_observers: set(&["obs-1"]),
        stale_observers: set(&["obs-2"]),
        unobserved: set(&["peer-silent"]),
    };
    assert!(after.has_gaps());

    let diff = changes(&before, &after);
    assert!(!diff.is_empty());
    assert_eq!(
        diff,
        TopologyChange {
            appeared: set(&["peer-new"]),
            vanished: set(&["peer-down"]),
            lost_sight: set(&["obs-2", "peer-silent"]),
            went_stale: set(&["obs-2"]),
            links_added: [("obs-1".to_owned(), "peer-new".to_owned())]
                .into_iter()
                .collect(),
            links_lost: [
                ("obs-1".to_owned(), "peer-down".to_owned()),
                ("obs-2".to_owned(), "peer-silent".to_owned()),
            ]
            .into_iter()
            .collect(),
        }
    );
}

#[test]
fn routing_state_supports_dynamic_and_static_rollback_modes_and_validation_due() {
    let gate = IngestGate::new(
        Vec::new(),
        FreshnessWindow {
            max_age: 60,
            max_future_skew: 5,
        },
    );
    let static_link = ("peer-a".to_owned(), "peer-b".to_owned());
    let policy = RoutingPolicy {
        mode: RoutingMode::Dynamic,
        max_ttl: 120,
        revalidate_after: 30,
        configured_peers: set(&["peer-a", "peer-b", "peer-c"]),
        static_links: [static_link.clone()].into_iter().collect(),
    };

    let mut state = RoutingState::new("fleet-west".to_owned(), gate, policy);
    assert_eq!(state.scope(), "fleet-west");
    assert_eq!(state.mode(), RoutingMode::Dynamic);
    assert_eq!(state.held_observation_count(), 0);
    assert_eq!(state.stale_observation_count(100), 0);
    assert_eq!(state.observation("peer-a"), None);

    // Dynamic mode with no observations marks all configured peers unobserved and due for validation.
    let dyn_topo = state.topology(100);
    assert!(dyn_topo.links.is_empty());
    assert_eq!(dyn_topo.unobserved, set(&["peer-a", "peer-b", "peer-c"]));
    assert!(dyn_topo.has_gaps());
    assert_eq!(
        state.validation_due(100),
        set(&["peer-a", "peer-b", "peer-c"])
    );

    // Switching to Static rollback uses explicit static_links and validates nothing.
    state.set_mode(RoutingMode::Static);
    assert_eq!(state.mode(), RoutingMode::Static);
    let static_topo = state.topology(100);
    assert_eq!(static_topo.links, [static_link].into_iter().collect());
    assert_eq!(static_topo.unobserved, set(&["peer-c"]));
    assert!(state.validation_due(100).is_empty());
    assert_eq!(state.prune(200), 0);
}

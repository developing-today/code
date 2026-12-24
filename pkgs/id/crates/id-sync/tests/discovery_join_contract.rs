#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::announcement::{Announcement, Occupancy, Subject, Visibility};
use id_sync::discovery_client::{ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE};
use id_sync::discovery_join::{
    DIRECT_DISCLOSURE, FACTS_ABSENT_DISCLOSURE, FactsState, JoinRoute, facts_state, route_for,
};

#[test]
fn join_route_and_route_for_enforce_relay_required() {
    let mut cfg = ClientDiscoveryConfig::fresh_self_host();
    let direct = route_for(&cfg, Some("https://relay.example.com")).unwrap();
    assert_eq!(
        direct,
        JoinRoute::DirectAllowed {
            relay: Some("https://relay.example.com".to_owned()),
        }
    );
    assert!(direct.opens_direct());
    assert_eq!(direct.disclosure(), DIRECT_DISCLOSURE);

    cfg.relay_required = true;
    let relay_only = route_for(&cfg, Some("https://relay.example.com")).unwrap();
    assert_eq!(
        relay_only,
        JoinRoute::RelayOnly {
            relay: "https://relay.example.com".to_owned(),
        }
    );
    assert!(!relay_only.opens_direct());
    assert_eq!(relay_only.disclosure(), RELAY_REQUIRED_DISCLOSURE);
    assert!(route_for(&cfg, None).is_err());
}

#[test]
fn facts_state_absent_discloses_warning() {
    let ann = Announcement {
        world_id: [1u8; 32],
        name: "No Facts".to_owned(),
        description: "Test".to_owned(),
        subject: Subject::Program {
            content_hash: [2u8; 32],
        },
        occupancy: Occupancy::HasRoom,
        tags: Vec::new(),
        visibility: Visibility::Listed,
        issued_at: 100,
        expires_at: 200,
        seq: 1,
        facts_hash: None,
    };
    let state = facts_state(&ann, None);
    assert_eq!(state, FactsState::Absent);
    assert!(!state.is_verified());
    assert_eq!(state.disclosure(), FACTS_ABSENT_DISCLOSURE);
}

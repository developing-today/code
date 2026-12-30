#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, Subject, Visibility};
use id_sync::discovery_client::ClientDiscoveryConfig;
use id_sync::discovery_join::{
    DIRECT_DISCLOSURE, FACTS_ABSENT_DISCLOSURE, FactsState, JoinRoute, client_resolver,
    facts_state, route_for,
};
use id_sync::registry::Registry;

#[test]
fn route_for_enforces_relay_required_and_allows_direct_when_disabled() {
    let mut relay_only = ClientDiscoveryConfig::fresh_self_host();
    relay_only.relay_required = true;
    assert!(route_for(&relay_only, None).is_err());

    let route = route_for(&relay_only, Some("https://relay.example.com")).unwrap();
    assert_eq!(
        route,
        JoinRoute::RelayOnly {
            relay: "https://relay.example.com".to_owned(),
        }
    );
    assert!(!route.opens_direct());
    assert!(!route.disclosure().is_empty());

    let mut direct_cfg = ClientDiscoveryConfig::fresh_self_host();
    direct_cfg.relay_required = false;
    let direct = route_for(&direct_cfg, None).unwrap();
    assert_eq!(direct, JoinRoute::DirectAllowed { relay: None });
    assert!(direct.opens_direct());
    assert_eq!(direct.disclosure(), DIRECT_DISCLOSURE);
}

#[test]
fn facts_state_absent_reports_unverified_and_disclosure() {
    let sk = SigningKey::from_bytes(&[31; 32]);
    let ann = Announcement {
        world_id: sk.verifying_key().to_bytes(),
        name: "No Facts World".to_owned(),
        description: "No facts attached".to_owned(),
        subject: Subject::Endpoint {
            node_id: [0x33; 32],
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: vec![],
        visibility: Visibility::Listed,
        issued_at: 1_000,
        expires_at: 4_000,
        seq: 1,
        facts_hash: None,
    };

    let state = facts_state(&ann, None);
    assert_eq!(state, FactsState::Absent);
    assert!(!state.is_verified());
    assert_eq!(state.disclosure(), FACTS_ABSENT_DISCLOSURE);
}

#[test]
fn client_resolver_keeps_only_subscribed_registries() {
    let reg_a = SigningKey::from_bytes(&[32; 32]);
    let reg_b = SigningKey::from_bytes(&[33; 32]);
    let mut ra = Registry::new(reg_a.clone(), "policy a").unwrap();
    let mut rb = Registry::new(reg_b, "policy b").unwrap();
    let list_a = ra.publish(1_000).unwrap();
    let list_b = rb.publish(1_000).unwrap();

    let cfg = ClientDiscoveryConfig::hosted_with_curated(reg_a.verifying_key().to_bytes());
    let resolver = client_resolver(&cfg, None, vec![list_a, list_b]);
    assert_eq!(resolver.registries().len(), 1);
    assert_eq!(
        resolver.registries()[0].list.registry_key,
        reg_a.verifying_key().to_bytes()
    );
}

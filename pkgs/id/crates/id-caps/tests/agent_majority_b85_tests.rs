#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::agent_majority::{
    ProfileStore, ReviewProminence, VISITOR_ROLE, VisitorError, Visitors, WorldProfile,
    starter_visitor_role, visitor_summary,
};
use id_caps::role_config::RoleRegistry;

#[test]
fn world_profile_constructors_and_starter_visitor_role_match_defaults() {
    let ordinary = WorldProfile::ordinary();
    assert!(!ordinary.agent_majority);
    assert_eq!(ordinary.visitor_role, VISITOR_ROLE);

    let majority = WorldProfile::agent_majority();
    assert!(majority.agent_majority);
    assert_eq!(majority.visitor_defaults.review_prominence, ReviewProminence::Prominent);

    let role = starter_visitor_role();
    assert_eq!(role.name, VISITOR_ROLE);
    assert!(role.validate().is_ok());
}

#[test]
fn profile_store_enforces_owner_only_updates() {
    let mut registry = RoleRegistry::new("w1");
    registry.upsert(starter_visitor_role(), "owner-1", 10);

    let mut store = ProfileStore::new("w1", "owner-1");
    assert_eq!(store.version(), 0);
    assert_eq!(
        store.set(&registry, "not-owner", WorldProfile::agent_majority(), 20),
        Err(VisitorError::NotOwner)
    );

    let v = store
        .set(&registry, "owner-1", WorldProfile::agent_majority(), 30)
        .expect("owner may set profile");
    assert_eq!(v, 1);
    assert!(store.profile().agent_majority);
    assert_eq!(store.events().len(), 1);
}

#[test]
fn visitors_grant_revoke_and_quiet_summary() {
    let mut registry = RoleRegistry::new("w1");
    registry.upsert(starter_visitor_role(), "owner-1", 10);

    let mut visitors = Visitors::new("w1", "owner-1");
    let key = [0xAA; 32];
    assert!(!visitors.is_visitor(&key));
    visitors.grant(&registry, "owner-1", key, VISITOR_ROLE, 100).unwrap();
    assert!(visitors.is_visitor(&key));

    visitors.revoke("owner-1", &key, 200).unwrap();
    assert!(!visitors.is_visitor(&key));

    let summary = visitor_summary(&[], None, 200);
    assert!(summary.is_quiet());
}

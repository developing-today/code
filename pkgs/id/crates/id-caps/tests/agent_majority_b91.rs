#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::agent_majority::{
    DEFAULT_SUMMARY_CADENCE_SECS, ProfileStore, ReviewProminence, VISITOR_ROLE, VisitorDefaults,
    VisitorError, WorldProfile, starter_visitor_role,
};
use id_caps::role_config::RoleRegistry;
use id_caps::world_scopes::WorldScopes;

#[test]
fn world_profile_presets_and_starter_visitor_role_match_defaults() {
    let ordinary = WorldProfile::ordinary();
    assert!(!ordinary.agent_majority);
    assert_eq!(ordinary.visitor_role, VISITOR_ROLE);
    assert_eq!(ordinary.visitor_defaults, VisitorDefaults::default());
    assert_eq!(
        ordinary.visitor_defaults.summary_cadence_secs,
        DEFAULT_SUMMARY_CADENCE_SECS
    );

    let majority = WorldProfile::agent_majority();
    assert!(majority.agent_majority);
    assert!(majority.visitor_defaults.presence_emphasis);
    assert_eq!(
        majority.visitor_defaults.review_prominence,
        ReviewProminence::Prominent
    );

    let role = starter_visitor_role();
    assert_eq!(role.name, VISITOR_ROLE);
    assert_eq!(role.ceiling, WorldScopes::JOIN.union(WorldScopes::CHAT));
}

#[test]
fn profile_store_rejects_non_owner_and_unknown_role() {
    let registry = RoleRegistry::default();
    let mut store = ProfileStore::new("world-1", "owner-alice");
    assert_eq!(store.version(), 0);

    let err = store
        .set(&registry, "intruder-bob", WorldProfile::agent_majority(), 100)
        .expect_err("non-owner refused");
    assert_eq!(err, VisitorError::NotOwner);
    assert_eq!(store.version(), 0);
    assert_eq!(store.events().len(), 1);

    let mut bad_profile = WorldProfile::ordinary();
    bad_profile.visitor_role = "nonexistent-role".to_owned();
    let err2 = store
        .set(&registry, "owner-alice", bad_profile, 200)
        .expect_err("unknown role refused");
    assert_eq!(err2, VisitorError::UnknownRole);
}

#[test]
fn profile_store_json_contains_world_version_and_profile() {
    let store = ProfileStore::new("world-json", "owner-1");
    let json = store.to_json();
    assert_eq!(json["world"], "world-json");
    assert_eq!(json["version"], 0);
    assert_eq!(json["profile"]["agent_majority"], false);
}

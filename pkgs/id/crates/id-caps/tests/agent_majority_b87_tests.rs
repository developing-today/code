#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::agent_majority::{
    DEFAULT_SUMMARY_CADENCE_SECS, EVENT_OWNER_OVERRIDE, EVENT_PRESENCE_ENTER, EVENT_PROFILE_SET,
    EVENT_VISITOR_ACT, EVENT_VISITOR_GRANT, EVENT_VISITOR_REVOKE, MAX_REASON_BYTES, ProfileStore,
    ReviewProminence, VISITOR_ROLE, VisitorDefaults, WorldProfile, starter_visitor_role,
};

#[test]
fn world_profile_presets_and_defaults_are_well_formed() {
    let defaults = VisitorDefaults::default();
    assert_eq!(defaults.summary_cadence_secs, DEFAULT_SUMMARY_CADENCE_SECS);
    assert_eq!(MAX_REASON_BYTES, 1024);

    let ordinary = WorldProfile::ordinary();
    assert!(!ordinary.agent_majority);
    assert_eq!(ordinary.visitor_role, VISITOR_ROLE);

    let majority = WorldProfile::agent_majority();
    assert!(majority.agent_majority);
    assert_eq!(majority.visitor_role, VISITOR_ROLE);
    assert_ne!(
        serde_json::to_string(&ordinary).unwrap(),
        serde_json::to_string(&majority).unwrap()
    );
}

#[test]
fn starter_visitor_role_and_event_constants_are_non_empty() {
    let starter = starter_visitor_role();
    assert_eq!(starter.name, VISITOR_ROLE);

    for kind in [
        EVENT_PROFILE_SET,
        EVENT_VISITOR_GRANT,
        EVENT_VISITOR_REVOKE,
        EVENT_VISITOR_ACT,
        EVENT_OWNER_OVERRIDE,
        EVENT_PRESENCE_ENTER,
    ] {
        assert!(!kind.is_empty());
    }
}

#[test]
fn profile_store_initializes_ordinary_profile_and_serializes() {
    let store = ProfileStore::new("world-1", "owner-1");
    assert!(!store.profile().agent_majority);
    assert_eq!(store.version(), 0);
    assert!(store.events().is_empty());

    let json = store.to_json();
    assert!(json.is_object());
    let _ = ReviewProminence::default();
}

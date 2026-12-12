#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::agent_majority::{
    DEFAULT_SUMMARY_CADENCE_SECS, EVENT_OWNER_OVERRIDE, EVENT_PRESENCE_ENTER, EVENT_PROFILE_SET,
    EVENT_VISITOR_ACT, EVENT_VISITOR_GRANT, EVENT_VISITOR_REVOKE, MAX_REASON_BYTES, PresenceRoster,
    ProfileStore, ReviewProminence, VISITOR_ROLE, VisitorDefaults, Visitors, WorldProfile,
    starter_visitor_role,
};

#[test]
fn constants_and_world_profile_presets() {
    assert_eq!(EVENT_PROFILE_SET, "world.profile.set");
    assert_eq!(EVENT_VISITOR_GRANT, "visitor.grant");
    assert_eq!(EVENT_VISITOR_REVOKE, "visitor.revoke");
    assert_eq!(EVENT_VISITOR_ACT, "visitor.act");
    assert_eq!(EVENT_OWNER_OVERRIDE, "visitor.owner_override");
    assert_eq!(EVENT_PRESENCE_ENTER, "presence.enter");
    assert_eq!(VISITOR_ROLE, "visitor");
    assert_eq!(DEFAULT_SUMMARY_CADENCE_SECS, 900);
    assert_eq!(MAX_REASON_BYTES, 1024);

    let ordinary = WorldProfile::ordinary();
    assert!(!ordinary.agent_majority);
    assert_eq!(ordinary.visitor_role, VISITOR_ROLE);
    assert_eq!(ordinary.visitor_defaults, VisitorDefaults::default());

    let majority = WorldProfile::agent_majority();
    assert!(majority.agent_majority);
    assert!(majority.visitor_defaults.presence_emphasis);
    assert_eq!(
        majority.visitor_defaults.review_prominence,
        ReviewProminence::Prominent
    );
}

#[test]
fn profile_store_and_starter_visitor_role_initialize_cleanly() {
    let store = ProfileStore::new("world-1", "owner-1");
    assert_eq!(store.version(), 0);
    assert!(!store.profile().agent_majority);
    assert!(store.events().is_empty());
    assert!(store.to_json().is_object());

    let role = starter_visitor_role();
    assert_eq!(role.name, VISITOR_ROLE);
}

#[test]
fn visitors_and_presence_roster_start_empty() {
    let visitors = Visitors::new("world-1", "owner-1");
    assert!(visitors.grants().is_empty());
    assert!(visitors.events().is_empty());
    assert!(!visitors.is_visitor(&[1u8; 32]));
    assert_eq!(visitors.last_seen(&[1u8; 32]), None);

    let roster = PresenceRoster::new("world-1");
    assert!(roster.events().is_empty());
    let view = roster.view(&WorldProfile::ordinary());
    assert!(view.lines.is_empty());
}

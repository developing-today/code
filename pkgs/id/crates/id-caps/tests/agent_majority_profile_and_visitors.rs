#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_caps::agent_majority::{
    Entrant, PresenceRoster, ProfileStore, VisitorAct, VisitorError, Visitors, WorldProfile,
    starter_visitor_role,
};
use id_caps::role_config::RoleRegistry;

#[test]
fn profile_store_enforces_owner_and_tracks_versions() {
    let mut registry = RoleRegistry::new("studio");
    registry.install_starters("owner", 100);
    assert!(
        registry
            .upsert(starter_visitor_role(), "owner", 100)
            .decision
            .is_ok()
    );

    let mut store = ProfileStore::new("studio", "owner");
    assert!(!store.profile().agent_majority);
    assert_eq!(store.version(), 0);

    let err = store
        .set(&registry, "intruder", WorldProfile::agent_majority(), 101)
        .unwrap_err();
    assert_eq!(err, VisitorError::NotOwner);

    let ver = store
        .set(&registry, "owner", WorldProfile::agent_majority(), 102)
        .unwrap();
    assert_eq!(ver, 1);
    assert!(store.profile().agent_majority);
    assert!(store.to_json().is_object());
    assert_eq!(store.events().len(), 2);
}

#[test]
fn visitors_grant_act_arrive_depart_and_presence_roster() {
    let mut registry = RoleRegistry::new("studio");
    registry.install_starters("owner", 100);
    assert!(
        registry
            .upsert(starter_visitor_role(), "owner", 100)
            .decision
            .is_ok()
    );

    let human = [9_u8; 32];
    let mut visitors = Visitors::new("studio", "owner");
    visitors
        .grant(&registry, "owner", human, "visitor", 100)
        .unwrap();
    assert!(visitors.is_visitor(&human));
    assert_eq!(visitors.grants().len(), 1);

    visitors
        .act(&registry, &human, &VisitorAct::PostChat, 110)
        .unwrap();
    let summary = visitors.arrive(&human, &[], 120).unwrap();
    assert!(summary.is_quiet());

    visitors.depart(&human, 130);
    assert_eq!(visitors.last_seen(&human), Some(130));

    visitors.revoke("owner", &human, 140).unwrap();
    assert!(!visitors.is_visitor(&human));

    let mut roster = PresenceRoster::new("studio");
    roster
        .enter(
            &registry,
            Entrant::Human {
                key: human,
                name: "drew".to_owned(),
                role: "visitor".to_owned(),
            },
            150,
        )
        .unwrap();
    let view = roster.view(&WorldProfile::agent_majority());
    assert_eq!(view.humans, 1);
    assert_eq!(view.agents, 0);
    roster.leave(&human);
    assert_eq!(roster.view(&WorldProfile::ordinary()).humans, 0);
}

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::agent_majority::{
    ProfileStore, ReviewProminence, VISITOR_ROLE, VisitorAct, VisitorError, Visitors, WorldProfile,
    starter_visitor_role,
};
use id_caps::role_config::RoleRegistry;
use id_caps::work_surfaces::SurfaceId;

fn registry_with_visitor() -> RoleRegistry {
    let mut reg = RoleRegistry::new("world-1");
    let _ = reg.upsert(starter_visitor_role(), "owner-a", 10);
    reg
}

#[test]
fn profile_store_enforces_owner_only_and_valid_visitor_role() {
    let reg = registry_with_visitor();
    let mut store = ProfileStore::new("world-1", "owner-a");
    assert!(!store.profile().agent_majority);
    assert_eq!(store.version(), 0);

    assert_eq!(
        store.set(&reg, "not-owner", WorldProfile::agent_majority(), 20),
        Err(VisitorError::NotOwner)
    );

    let mut bad = WorldProfile::agent_majority();
    bad.visitor_role = "nonexistent".to_owned();
    assert_eq!(
        store.set(&reg, "owner-a", bad, 30),
        Err(VisitorError::UnknownRole)
    );

    let ver = store
        .set(&reg, "owner-a", WorldProfile::agent_majority(), 40)
        .unwrap();
    assert_eq!(ver, 1);
    assert!(store.profile().agent_majority);
    assert_eq!(
        store.profile().visitor_defaults.review_prominence,
        ReviewProminence::Prominent
    );
    assert_eq!(store.events().len(), 3);
}

#[test]
fn visitor_grant_act_and_revoke_follow_role_ceiling() {
    let reg = registry_with_visitor();
    let mut visitors = Visitors::new("world-1", "owner-a");
    let key = [7u8; 32];

    assert_eq!(
        visitors.grant(&reg, "intruder", key, VISITOR_ROLE, 100),
        Err(VisitorError::NotOwner)
    );
    assert!(
        visitors
            .grant(&reg, "owner-a", key, VISITOR_ROLE, 101)
            .is_ok()
    );
    assert!(visitors.is_visitor(&key));
    assert_eq!(
        visitors.grant(&reg, "owner-a", key, VISITOR_ROLE, 102),
        Err(VisitorError::AlreadyGranted)
    );

    assert!(
        visitors
            .act(
                &reg,
                &key,
                &VisitorAct::Observe {
                    surface: SurfaceId::Board("tasks".to_owned()),
                },
                103,
            )
            .is_ok()
    );
    assert!(visitors.act(&reg, &key, &VisitorAct::PostChat, 104).is_ok());

    assert_eq!(
        visitors.act(
            &reg,
            &key,
            &VisitorAct::Override {
                board: "tasks".to_owned(),
                item: 1,
            },
            105,
        ),
        Err(VisitorError::OwnerOnly)
    );

    assert!(visitors.revoke("owner-a", &key, 106).is_ok());
    assert!(!visitors.is_visitor(&key));
    assert_eq!(
        visitors.act(&reg, &key, &VisitorAct::PostChat, 107),
        Err(VisitorError::NotAVisitor)
    );
}

#[test]
fn visitor_act_outside_ceiling_is_refused_with_stable_code() {
    let reg = registry_with_visitor();
    let mut visitors = Visitors::new("world-1", "owner-a");
    let key = [9u8; 32];
    visitors
        .grant(&reg, "owner-a", key, VISITOR_ROLE, 200)
        .unwrap();

    let err = visitors
        .act(
            &reg,
            &key,
            &VisitorAct::Review {
                document: "spec".to_owned(),
            },
            201,
        )
        .unwrap_err();
    assert_eq!(err.code(), "outside_ceiling");
}

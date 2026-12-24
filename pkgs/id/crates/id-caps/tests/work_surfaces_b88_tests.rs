#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::role_config::RoleRegistry;
use id_caps::work_surfaces::{
    BoardDefinition, DEFAULT_RETAINED_CHANGES, EVENT_BOARD_DEFINE, EVENT_ITEM_CREATE, ItemDraft,
    MAX_TITLE_BYTES, Priority, SurfaceActor, WorkSurfaces,
};

#[test]
fn work_surfaces_constants_and_empty_initial_state() {
    let surfaces = WorkSurfaces::new("world-ws");
    assert_eq!(surfaces.world(), "world-ws");
    assert_eq!(surfaces.revision(), 0);
    assert!(surfaces.events().is_empty());
    assert_eq!(EVENT_BOARD_DEFINE, "surface.board.define");
    assert_eq!(EVENT_ITEM_CREATE, "surface.item.create");
    assert_eq!(MAX_TITLE_BYTES, 200);
    assert_eq!(DEFAULT_RETAINED_CHANGES, 1024);
}

#[test]
fn owner_can_define_starter_board_and_create_item() {
    let mut surfaces = WorkSurfaces::new("world-ws");
    let registry = RoleRegistry::new("world-ws");
    let owner = SurfaceActor::owner("alice");

    let rev1 = surfaces
        .define_board(&owner, BoardDefinition::starter("backlog"), 1_700_000_000)
        .unwrap();
    assert_eq!(rev1, 1);

    let item_id = surfaces
        .create_item(
            &registry,
            &owner,
            "backlog",
            ItemDraft {
                artifacts: Vec::new(),
                blocked_by: std::collections::BTreeSet::new(),
                title: "Ship tests".to_owned(),
                description: "Cover work_surfaces".to_owned(),
                priority: Priority::High,
            },
            1_700_000_001,
        )
        .unwrap();
    assert!(item_id >= 1);
    assert!(surfaces.revision() > rev1);
}

#[test]
fn expire_claims_returns_empty_when_no_claims_exist() {
    let mut surfaces = WorkSurfaces::with_retention("world-ws", 16);
    assert!(surfaces.expire_claims(1_700_000_000).is_empty());
}

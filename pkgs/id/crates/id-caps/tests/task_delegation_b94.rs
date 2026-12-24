#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::role_config::RoleRegistry;
use id_caps::task_delegation::{
    Assignee, DELEGATION_STATES, DelegationError, MAX_REASON_BYTES, TaskDelegation,
    delegation_board,
};
use id_caps::work_surfaces::{ItemDraft, SurfaceActor, WorkSurfaces};

#[test]
fn delegation_board_carries_canonical_states_and_assignee_role() {
    let board = delegation_board("sprint");
    assert_eq!(board.name, "sprint");
    assert_eq!(DELEGATION_STATES.len(), 5);

    let assignee = Assignee::role("worker");
    assert_eq!(assignee.acting_role(), "worker");
}

#[test]
fn owner_release_refuses_non_owner_and_empty_or_oversized_reason() {
    let mut surfaces = WorkSurfaces::new("world-td");
    let registry = RoleRegistry::new("world-td");
    let mut td = TaskDelegation::new("world-td");
    let owner = SurfaceActor::owner("drew");
    surfaces
        .define_board(&owner, delegation_board("sprint"), 100)
        .unwrap();

    let non_owner = SurfaceActor::Host;
    assert_eq!(
        td.owner_release(&mut surfaces, &registry, &non_owner, "sprint", 1, "ok", 101),
        Err(DelegationError::NotOwner)
    );
    assert_eq!(
        td.owner_release(&mut surfaces, &registry, &owner, "sprint", 1, "   ", 102),
        Err(DelegationError::BadReason)
    );
    let long_reason = "x".repeat(MAX_REASON_BYTES + 1);
    assert_eq!(
        td.owner_release(
            &mut surfaces,
            &registry,
            &owner,
            "sprint",
            1,
            &long_reason,
            103
        ),
        Err(DelegationError::BadReason)
    );
}

#[test]
fn create_assigns_task_for_installed_starter_role_and_records_event() {
    let mut surfaces = WorkSurfaces::new("world-td");
    let mut registry = RoleRegistry::new("world-td");
    registry.install_starters("drew", 90);
    let starter = registry.records()[0].definition.name.clone();

    let owner = SurfaceActor::owner("drew");
    let mut board = delegation_board("sprint");
    board.roles.insert(
        starter.clone(),
        id_caps::work_surfaces::BoardPermissions {
            read: true,
            create: true,
            claim: true,
            move_items: true,
            close: true,
        },
    );
    surfaces.define_board(&owner, board, 100).unwrap();

    let mut td = TaskDelegation::new("world-td");
    let item_id = td
        .create(
            &mut surfaces,
            &registry,
            &owner,
            None,
            "sprint",
            ItemDraft {
                title: "audit task".to_owned(),
                description: String::new(),
                priority: Default::default(),
                blocked_by: Default::default(),
                artifacts: Vec::new(),
            },
            Assignee::role(&starter),
            110,
        )
        .unwrap();
    assert!(td.assignment("sprint", item_id).is_some());
    assert!(!td.events().is_empty());
}

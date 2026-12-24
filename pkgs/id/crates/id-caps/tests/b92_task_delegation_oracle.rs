#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::role_config::RoleRegistry;
use id_caps::task_delegation::{
    Assignee, DELEGATION_STATES, DelegationError, TaskDelegation, delegation_board,
};
use id_caps::work_surfaces::{ItemDraft, SurfaceActor, WorkSurfaces};

fn setup() -> (WorkSurfaces, RoleRegistry, TaskDelegation) {
    let mut surfaces = WorkSurfaces::new("world-del");
    let mut reg = RoleRegistry::new("world-del");
    reg.install_starters("owner", 1_000);
    let owner = SurfaceActor::owner("owner");
    surfaces
        .define_board(&owner, delegation_board("queue"), 1_000)
        .unwrap();
    (surfaces, reg, TaskDelegation::new("world-del"))
}

#[test]
fn delegation_board_defines_expected_five_states() {
    let board = delegation_board("queue");
    let expected: Vec<String> = DELEGATION_STATES.iter().map(|s| (*s).to_owned()).collect();
    assert_eq!(board.states, expected);
}

#[test]
fn create_assigns_valid_role_and_records_event() {
    let (mut surfaces, reg, mut del) = setup();
    let owner = SurfaceActor::owner("owner");
    // delegation_board (BoardDefinition::starter) grants claim to the
    // participant role; assign
    // to a role that can actually claim (create refuses others with
    // AssigneeCannotClaim).
    let role_name = reg
        .records()
        .iter()
        .find(|r| r.definition.name == "participant")
        .map(|r| r.definition.name.clone())
        .unwrap_or_else(|| reg.records()[0].definition.name.clone());
    let draft = ItemDraft {
        title: "audit module".to_owned(),
        ..ItemDraft::default()
    };
    let item_id = del
        .create(
            &mut surfaces,
            &reg,
            &owner,
            None,
            "queue",
            draft,
            Assignee::role(&role_name),
            1_010,
        )
        .unwrap();
    let assignment = del.assignment("queue", item_id).unwrap();
    assert_eq!(assignment.assignee.acting_role(), role_name);
    assert!(!del.events().is_empty());
}

#[test]
fn create_refuses_unknown_assignee_role() {
    let (mut surfaces, reg, mut del) = setup();
    let owner = SurfaceActor::owner("owner");
    let draft = ItemDraft {
        title: "orphan task".to_owned(),
        ..ItemDraft::default()
    };
    let err = del
        .create(
            &mut surfaces,
            &reg,
            &owner,
            None,
            "queue",
            draft,
            Assignee::role("no-such-role"),
            1_020,
        )
        .unwrap_err();
    assert_eq!(err, DelegationError::UnknownRole);
}

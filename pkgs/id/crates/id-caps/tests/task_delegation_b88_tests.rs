#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::task_delegation::{
    Assignee, DELEGATION_STATES, DelegationError, EVENT_TASK_ASSIGN, EVENT_TASK_CLAIM,
    EVENT_TASK_CREATE, EVENT_TASK_EXPIRE, EVENT_TASK_OWNER_RELEASE, EVENT_TASK_TRANSITION,
    MAX_REASON_BYTES, TASK_ACT_CHARGE, TaskDelegation, delegation_board,
};
use id_caps::work_surfaces::WorkSurfaces;

#[test]
fn delegation_board_matches_standard_states_and_constants() {
    let board = delegation_board("triage");
    assert_eq!(board.name, "triage");
    assert_eq!(board.states.len(), DELEGATION_STATES.len());
    assert_eq!(EVENT_TASK_CREATE, "task.create");
    assert_eq!(EVENT_TASK_ASSIGN, "task.assign");
    assert_eq!(EVENT_TASK_CLAIM, "task.claim");
    assert_eq!(EVENT_TASK_TRANSITION, "task.transition");
    assert_eq!(EVENT_TASK_OWNER_RELEASE, "task.owner_release");
    assert_eq!(EVENT_TASK_EXPIRE, "task.expire");
    assert_eq!(MAX_REASON_BYTES, 1024);
    assert!(TASK_ACT_CHARGE.tool_calls >= 1);
}

#[test]
fn assignee_extracts_acting_role_for_both_variants() {
    let by_role = Assignee::role("builder");
    assert_eq!(by_role.acting_role(), "builder");

    let by_agent = Assignee::Agent {
        agent: "00112233".to_owned(),
        role: "reviewer".to_owned(),
    };
    assert_eq!(by_agent.acting_role(), "reviewer");
}

#[test]
fn task_delegation_starts_empty_and_error_codes_are_non_empty() {
    let mut del = TaskDelegation::new("world-del");
    let mut surfaces = WorkSurfaces::new("world-del");
    assert!(del.events().is_empty());
    assert!(del.assignment("triage", 1).is_none());
    assert!(del.expire(&mut surfaces, 1_700_000_000).is_empty());

    assert!(!DelegationError::UnknownRole.code().is_empty());
    assert!(!DelegationError::Unassigned.code().is_empty());
    assert!(!DelegationError::NotOwner.code().is_empty());
    assert!(!DelegationError::BadReason.code().is_empty());
}

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::task_delegation::{
    Assignee, DELEGATION_STATES, DelegationError, MAX_REASON_BYTES, TASK_ACT_CHARGE,
    delegation_board,
};

#[test]
fn delegation_board_sets_canonical_states_and_reviewer_role() {
    assert_eq!(
        DELEGATION_STATES,
        ["open", "in-progress", "review", "done", "blocked"]
    );
    let board = delegation_board("sprint-b83");
    assert_eq!(board.name, "sprint-b83");
    assert_eq!(board.states.len(), 5);
    assert_eq!(board.closing_states, vec!["done".to_owned()]);
    let reviewer = board.roles.get("reviewer").expect("reviewer role present");
    assert!(reviewer.read);
    assert!(!reviewer.create);
    assert!(reviewer.claim);
    assert!(reviewer.move_items);
    assert!(reviewer.close);
}

#[test]
fn assignee_acting_role_works_for_role_and_agent_variants() {
    let by_role = Assignee::role("builder");
    assert_eq!(by_role.acting_role(), "builder");

    let by_agent = Assignee::Agent {
        agent: "agent-01".to_owned(),
        role: "reviewer".to_owned(),
    };
    assert_eq!(by_agent.acting_role(), "reviewer");
    assert_ne!(by_role, by_agent);
}

#[test]
fn delegation_error_codes_and_constants_are_non_empty() {
    assert_eq!(MAX_REASON_BYTES, 1024);
    assert_eq!(TASK_ACT_CHARGE.tool_calls, 1);
    let errors = [
        DelegationError::UnknownRole,
        DelegationError::Unassigned,
        DelegationError::NotAssignee,
        DelegationError::NotPermitted,
        DelegationError::NotOwner,
        DelegationError::BadReason,
    ];
    for err in &errors {
        assert!(!err.code().is_empty());
    }
}

use fleet_queue::work::lifecycle::{
    is_valid_transition, QueueState, WorkflowState, TRANSITIONS,
};

#[test]
fn queue_state_roundtrips_all_variants() {
    assert_eq!(QueueState::ALL.len(), 8);
    for state in QueueState::ALL {
        let wire = state.as_str();
        assert!(!wire.is_empty());
        assert_eq!(QueueState::from_stored(wire), Some(state));
    }
    assert_eq!(QueueState::from_stored("nonexistent_state"), None);
}

#[test]
fn workflow_state_terminal_flags_and_transitions_are_consistent() {
    assert_eq!(WorkflowState::ALL.len(), 8);
    assert!(WorkflowState::Completed.is_terminal());
    assert!(WorkflowState::Cancelled.is_terminal());
    assert!(WorkflowState::Failed.is_terminal());
    assert!(!WorkflowState::Open.is_terminal());
    assert!(!WorkflowState::Active.is_terminal());

    assert!(!TRANSITIONS.is_empty());
    for &(from, to) in TRANSITIONS {
        assert!(is_valid_transition(from, to));
    }
    assert!(!is_valid_transition(
        WorkflowState::Completed,
        WorkflowState::Active
    ));
}

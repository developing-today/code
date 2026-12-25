#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::intranet::{StepUpEvent, StepUpPolicy, StepUpState};

#[test]
fn step_up_window_grants_for_declared_event_and_expires_at_boundary() {
    let policy = StepUpPolicy {
        events: std::iter::once(StepUpEvent::AdminAction).collect(),
        window_seconds: 300,
    };
    let mut state = StepUpState::default();

    // Undeclared event never requires step-up and complete_step_up returns None.
    assert!(!state.step_up_required(
        &policy,
        "alice",
        StepUpEvent::PrivilegeEscalation,
        None,
        1000
    ));
    assert!(
        state
            .complete_step_up(
                &policy,
                2,
                "alice",
                StepUpEvent::PrivilegeEscalation,
                None,
                1000
            )
            .is_none()
    );

    // Declared event requires step-up initially.
    assert!(state.step_up_required(&policy, "alice", StepUpEvent::AdminAction, None, 1000));
    let log = state
        .complete_step_up(&policy, 2, "alice", StepUpEvent::AdminAction, None, 1000)
        .expect("declared event completes");
    assert_eq!(log.expires_at, 1300);
    assert_eq!(log.declaration_version, 2);

    assert!(state.window_live("alice", StepUpEvent::AdminAction, 1299));
    assert!(!state.step_up_required(&policy, "alice", StepUpEvent::AdminAction, None, 1299));
    // At exact expiry timestamp, window is no longer live.
    assert!(!state.window_live("alice", StepUpEvent::AdminAction, 1300));
    assert!(state.step_up_required(&policy, "alice", StepUpEvent::AdminAction, None, 1300));
}

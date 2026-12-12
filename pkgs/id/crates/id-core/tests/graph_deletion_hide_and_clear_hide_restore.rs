//! Integration tests pinning `Hide` and `ClearHide` prior-state preservation
//! in `id_core::graph::deletion::DeletionStateMachine`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::deletion::{
    DeletionAction, DeletionState, DeletionStateMachine, TransitionOutcome,
};
use p2panda_core::SigningKey;

#[test]
fn hide_wraps_prior_state_and_clear_hide_restores_it_while_mismatch_is_idempotent() {
    let key = SigningKey::from_bytes(&[3; 32]);
    let mut sm = DeletionStateMachine::new([0xcc; 32]);

    sm.apply("alice", DeletionAction::Request { request_id: 5 }, &key)
        .unwrap();
    assert_eq!(
        sm.apply("mod", DeletionAction::Hide { ticket_id: 99 }, &key)
            .unwrap(),
        TransitionOutcome::Applied
    );
    assert_eq!(
        sm.state(),
        &DeletionState::HiddenInProjection {
            prior: Box::new(DeletionState::DeleteRequested { request_id: 5 }),
            ticket_id: 99,
        }
    );
    // Repeat Hide with same ticket is idempotent.
    assert_eq!(
        sm.apply("mod", DeletionAction::Hide { ticket_id: 99 }, &key)
            .unwrap(),
        TransitionOutcome::Idempotent
    );
    // ClearHide with wrong ticket is idempotent and leaves state hidden.
    assert_eq!(
        sm.apply("mod", DeletionAction::ClearHide { ticket_id: 100 }, &key)
            .unwrap(),
        TransitionOutcome::Idempotent
    );
    assert!(matches!(
        sm.state(),
        DeletionState::HiddenInProjection { .. }
    ));

    // Matching ClearHide restores DeleteRequested { request_id: 5 }.
    assert_eq!(
        sm.apply("mod", DeletionAction::ClearHide { ticket_id: 99 }, &key)
            .unwrap(),
        TransitionOutcome::Applied
    );
    assert_eq!(
        sm.state(),
        &DeletionState::DeleteRequested { request_id: 5 }
    );
}

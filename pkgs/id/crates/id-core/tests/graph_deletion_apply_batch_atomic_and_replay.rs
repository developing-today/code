//! Integration tests pinning `DeletionStateMachine::apply_batch` empty-batch
//! rejection, atomic rollback on error, and batch-ID replay idempotency.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::deletion::{
    DeletionAction, DeletionError, DeletionState, DeletionStateMachine, TransitionOutcome,
};
use p2panda_core::SigningKey;

#[test]
fn apply_batch_is_atomic_rejects_empty_and_deduplicates_batch_id() {
    let key = SigningKey::from_bytes(&[4; 32]);
    let mut sm = DeletionStateMachine::new([0xdd; 32]);

    assert_eq!(
        sm.apply_batch(1, "mod", &[], &key),
        Err(DeletionError::EmptyBatch)
    );

    // Second action fails (Queue request_id 99 != 1): whole batch rolls back.
    let failing = [
        DeletionAction::Request { request_id: 1 },
        DeletionAction::Queue {
            request_id: 99,
            ticket_id: 5,
        },
    ];
    assert!(matches!(
        sm.apply_batch(2, "mod", &failing, &key),
        Err(DeletionError::InvalidTransition(_))
    ));
    assert_eq!(sm.state(), &DeletionState::Available);
    assert!(sm.evidence().is_empty());

    // Valid batch succeeds and replaying batch_id 2 returns BatchAlreadyApplied.
    let valid = [
        DeletionAction::Request { request_id: 1 },
        DeletionAction::Queue {
            request_id: 1,
            ticket_id: 5,
        },
    ];
    assert_eq!(
        sm.apply_batch(2, "mod", &valid, &key).unwrap(),
        TransitionOutcome::Applied
    );
    assert_eq!(
        sm.apply_batch(2, "mod", &valid, &key).unwrap(),
        TransitionOutcome::BatchAlreadyApplied
    );
    assert_eq!(sm.evidence().len(), 2);
}

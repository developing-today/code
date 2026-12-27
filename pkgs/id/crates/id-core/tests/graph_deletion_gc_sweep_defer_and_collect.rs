//! Integration tests pinning `DeletionStateMachine::gc_sweep` deferral,
//! collection, and post-delete idempotency.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::deletion::{DeletionState, DeletionStateMachine, TransitionOutcome};
use p2panda_core::SigningKey;

#[test]
fn gc_sweep_defers_until_unreferenced_and_horizon_elapsed_then_is_idempotent() {
    let key = SigningKey::from_bytes(&[5; 32]);
    let mut sm = DeletionStateMachine::new([0xee; 32]);

    assert_eq!(
        sm.gc_sweep("gc", "ret-30d", true, true, &key).unwrap(),
        TransitionOutcome::Deferred
    );
    assert_eq!(sm.state(), &DeletionState::Available);
    assert_eq!(sm.evidence().last().unwrap().action, "gc_deferred");

    assert_eq!(
        sm.gc_sweep("gc", "ret-30d", false, false, &key).unwrap(),
        TransitionOutcome::Deferred
    );
    assert_eq!(sm.state(), &DeletionState::Available);
    assert_eq!(sm.evidence().len(), 2);

    assert_eq!(
        sm.gc_sweep("gc", "ret-30d", false, true, &key).unwrap(),
        TransitionOutcome::Applied
    );
    assert!(matches!(
        sm.state(),
        DeletionState::TrueDeletedOnThisServer { receipt_id: 3 }
    ));
    assert_eq!(
        sm.evidence().last().unwrap().action,
        "true_deleted_on_this_server"
    );

    // Repeating gc_sweep after true delete is idempotent with no extra evidence.
    assert_eq!(
        sm.gc_sweep("gc", "ret-30d", false, true, &key).unwrap(),
        TransitionOutcome::Idempotent
    );
    assert_eq!(sm.evidence().len(), 3);
}

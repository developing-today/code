//! Integration tests pinning `DeletionStateMachine` `Request -> Queue -> Grant`
//! lifecycle, idempotent repeats, and signed evidence verification.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::deletion::{
    DELETION_DOMAIN, DeletionAction, DeletionState, DeletionStateMachine, TransitionOutcome,
};
use p2panda_core::SigningKey;

#[test]
fn request_queue_grant_transitions_append_verified_evidence() {
    assert_eq!(DELETION_DOMAIN, "id.graph-deletion/v1");
    let key = SigningKey::from_bytes(&[1; 32]);
    let obj = [0xaa; 32];
    let mut sm = DeletionStateMachine::new(obj);
    assert_eq!(sm.object(), obj);
    assert_eq!(sm.state(), &DeletionState::Available);

    assert_eq!(
        sm.apply("alice", DeletionAction::Request { request_id: 10 }, &key)
            .unwrap(),
        TransitionOutcome::Applied
    );
    assert_eq!(
        sm.state(),
        &DeletionState::DeleteRequested { request_id: 10 }
    );
    assert_eq!(
        sm.apply("alice", DeletionAction::Request { request_id: 10 }, &key)
            .unwrap(),
        TransitionOutcome::Idempotent
    );

    assert_eq!(
        sm.apply(
            "mod",
            DeletionAction::Queue {
                request_id: 10,
                ticket_id: 77,
            },
            &key,
        )
        .unwrap(),
        TransitionOutcome::Applied
    );
    assert_eq!(
        sm.state(),
        &DeletionState::ModerationQueued {
            request_id: 10,
            ticket_id: 77,
        }
    );

    assert_eq!(
        sm.apply(
            "admin",
            DeletionAction::Grant {
                request_id: 10,
                policy_id: "pol-1".to_owned(),
            },
            &key,
        )
        .unwrap(),
        TransitionOutcome::Applied
    );
    assert_eq!(
        sm.state(),
        &DeletionState::TrueDeletedOnThisServer { receipt_id: 3 }
    );
    assert_eq!(sm.evidence().len(), 3);
    for (idx, ev) in sm.evidence().iter().enumerate() {
        assert_eq!(ev.sequence, (idx + 1) as u64);
        ev.verify().unwrap();
    }
}

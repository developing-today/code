//! Integration tests pinning `RequestReasoned` deliveries, `Decline` state,
//! and reopening a reasoned request after `DeleteDeclined`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::deletion::{
    DeleteRequestEnvelope, DeletionAction, DeletionState, DeletionStateMachine, TransitionOutcome,
};
use p2panda_core::SigningKey;

#[test]
fn reasoned_request_records_delivery_and_decline_allows_followup_request() {
    let key = SigningKey::from_bytes(&[2; 32]);
    let mut sm = DeletionStateMachine::new([0xbb; 32]);

    assert_eq!(
        sm.apply(
            "user",
            DeletionAction::RequestReasoned {
                request_id: 1,
                reason: "accidental post".to_owned(),
                delivered_to: vec!["author".to_owned(), "admin".to_owned()],
            },
            &key,
        )
        .unwrap(),
        TransitionOutcome::Applied
    );
    assert_eq!(
        sm.deliveries(),
        &[DeleteRequestEnvelope {
            request_id: 1,
            reason: "accidental post".to_owned(),
            delivered_to: vec!["author".to_owned(), "admin".to_owned()],
        }]
    );

    assert_eq!(
        sm.apply(
            "admin",
            DeletionAction::Decline {
                request_id: 1,
                reason: "needed for audit".to_owned(),
            },
            &key,
        )
        .unwrap(),
        TransitionOutcome::Applied
    );
    assert_eq!(sm.state(), &DeletionState::DeleteDeclined { request_id: 1 });
    assert_eq!(
        sm.apply(
            "admin",
            DeletionAction::Decline {
                request_id: 1,
                reason: "needed for audit".to_owned(),
            },
            &key,
        )
        .unwrap(),
        TransitionOutcome::Idempotent
    );

    // Follow-up reasoned request is allowed from DeleteDeclined.
    assert_eq!(
        sm.apply(
            "user",
            DeletionAction::RequestReasoned {
                request_id: 2,
                reason: "second appeal".to_owned(),
                delivered_to: vec!["owner".to_owned()],
            },
            &key,
        )
        .unwrap(),
        TransitionOutcome::Applied
    );
    assert_eq!(
        sm.state(),
        &DeletionState::DeleteRequested { request_id: 2 }
    );
    assert_eq!(sm.deliveries().len(), 2);
}

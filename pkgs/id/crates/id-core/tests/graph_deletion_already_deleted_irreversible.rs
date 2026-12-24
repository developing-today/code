//! Integration tests pinning irreversibility of `TrueDeletedOnThisServer` in
//! `id_core::graph::deletion::DeletionStateMachine`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::deletion::{
    DeletionAction, DeletionError, DeletionStateMachine, TransitionOutcome,
};
use p2panda_core::SigningKey;

#[test]
fn true_delete_blocks_all_non_delete_actions_and_keeps_delete_idempotent() {
    let key = SigningKey::from_bytes(&[6; 32]);
    let mut sm = DeletionStateMachine::new([0xf0; 32]);

    assert_eq!(
        sm.apply(
            "admin",
            DeletionAction::AdminTrueDelete {
                policy_id: "pol".to_owned(),
                references_override: true,
            },
            &key,
        )
        .unwrap(),
        TransitionOutcome::Applied
    );

    let blocked = [
        DeletionAction::Request { request_id: 1 },
        DeletionAction::RequestReasoned {
            request_id: 2,
            reason: "r".to_owned(),
            delivered_to: vec![*key.verifying_key().as_bytes()],
            delivery_signature: [0; 64],
        },
        DeletionAction::Decline {
            request_id: 1,
            reason: "no".to_owned(),
        },
        DeletionAction::Queue {
            request_id: 1,
            ticket_id: 1,
        },
        DeletionAction::Hide { ticket_id: 1 },
        DeletionAction::ClearHide { ticket_id: 1 },
    ];
    for action in blocked {
        assert_eq!(
            sm.apply("admin", action, &key),
            Err(DeletionError::AlreadyDeleted)
        );
    }

    assert_eq!(
        sm.apply(
            "admin",
            DeletionAction::AdminTrueDelete {
                policy_id: "pol".to_owned(),
                references_override: false,
            },
            &key,
        )
        .unwrap(),
        TransitionOutcome::Idempotent
    );
    assert_eq!(
        sm.apply(
            "admin",
            DeletionAction::Grant {
                request_id: 1,
                policy_id: "pol".to_owned(),
            },
            &key,
        )
        .unwrap(),
        TransitionOutcome::Idempotent
    );
}

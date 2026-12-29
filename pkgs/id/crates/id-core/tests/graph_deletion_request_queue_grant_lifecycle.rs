//! Integration tests pinning trusted `RequestReasoned` -> Queue -> Grant
//! transitions and signed evidence verification.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::deletion::{
    DELETION_DOMAIN, DeletionAction, DeletionError, DeletionState, DeletionStateMachine,
    TransitionOutcome, authenticated_actor_id, sign_request_delivery,
};
use p2panda_core::SigningKey;

const OBJECT: [u8; 32] = [0xaa; 32];

fn reasoned_request(
    request_id: u64,
    reason: &str,
    delivered_to: Vec<[u8; 32]>,
    delivery_key: &SigningKey,
) -> DeletionAction {
    let delivery_signature =
        sign_request_delivery(OBJECT, request_id, reason, &delivered_to, delivery_key).unwrap();
    DeletionAction::RequestReasoned {
        request_id,
        reason: reason.to_owned(),
        delivered_to,
        delivery_signature,
    }
}

#[test]
fn only_a_delivered_signing_key_can_grant_and_true_delete() {
    assert_eq!(DELETION_DOMAIN, "id.graph-deletion/v1");
    let delivery = SigningKey::from_bytes(&[1; 32]);
    let requester = SigningKey::from_bytes(&[2; 32]);
    let authority = SigningKey::from_bytes(&[3; 32]);
    let outsider = SigningKey::from_bytes(&[4; 32]);
    let obj = OBJECT;
    let mut sm = DeletionStateMachine::with_delivery_authority(obj, &delivery.verifying_key());
    let authorities = vec![*authority.verifying_key().as_bytes()];
    assert_eq!(sm.object(), obj);
    assert_eq!(sm.state(), &DeletionState::Available);

    assert_eq!(
        sm.apply(
            "alice",
            reasoned_request(10, "policy violation", authorities, &delivery),
            &requester,
        )
        .unwrap(),
        TransitionOutcome::Applied
    );
    assert_eq!(
        sm.apply(
            "mod",
            DeletionAction::Queue {
                request_id: 10,
                ticket_id: 77,
            },
            &requester,
        )
        .unwrap(),
        TransitionOutcome::Applied
    );

    let before = sm.clone();
    assert_eq!(
        sm.apply(
            &authenticated_actor_id(&outsider.verifying_key()),
            DeletionAction::Grant {
                request_id: 10,
                policy_id: "pol-1".to_owned(),
            },
            &outsider,
        ),
        Err(DeletionError::UnauthorizedAuthority)
    );
    assert_eq!(
        sm, before,
        "refused grants leave state and evidence unchanged"
    );

    assert_eq!(
        sm.apply(
            "admin",
            DeletionAction::Grant {
                request_id: 10,
                policy_id: "pol-1".to_owned(),
            },
            &authority,
        ),
        Err(DeletionError::UnauthorizedAuthority)
    );

    assert_eq!(
        sm.apply(
            &authenticated_actor_id(&authority.verifying_key()),
            DeletionAction::Grant {
                request_id: 10,
                policy_id: "pol-1".to_owned(),
            },
            &authority,
        )
        .unwrap(),
        TransitionOutcome::Applied
    );
    assert_eq!(
        sm.state(),
        &DeletionState::TrueDeletedOnThisServer { receipt_id: 3 }
    );
    assert_eq!(sm.evidence().len(), 3);
    assert_eq!(
        sm.evidence().last().unwrap().actor,
        authenticated_actor_id(&authority.verifying_key())
    );
    assert_eq!(
        sm.evidence().last().unwrap().action,
        "delete_request_granted"
    );
    for (idx, ev) in sm.evidence().iter().enumerate() {
        assert_eq!(ev.sequence, (idx + 1) as u64);
        ev.verify().unwrap();
    }
}

#[test]
fn self_delivered_atomic_batch_cannot_create_its_own_authority() {
    let trusted_delivery = SigningKey::from_bytes(&[20; 32]);
    let attacker = SigningKey::from_bytes(&[21; 32]);
    let mut sm =
        DeletionStateMachine::with_delivery_authority(OBJECT, &trusted_delivery.verifying_key());
    let before = sm.clone();
    let delivered_to = vec![*attacker.verifying_key().as_bytes()];
    let request = reasoned_request(1, "self-authorized", delivered_to, &attacker);
    let actor = authenticated_actor_id(&attacker.verifying_key());
    assert_eq!(
        sm.apply_batch(
            77,
            &actor,
            &[
                request,
                DeletionAction::Grant {
                    request_id: 1,
                    policy_id: "attack".to_owned(),
                },
            ],
            &attacker,
        ),
        Err(DeletionError::UnauthorizedAuthority)
    );
    assert_eq!(
        sm, before,
        "untrusted delivery proof rolls the entire batch back"
    );
}

#[test]
fn request_queue_grant_transitions_append_verified_evidence() {
    assert_eq!(DELETION_DOMAIN, "id.graph-deletion/v1");
    let key = SigningKey::from_bytes(&[1; 32]);
    let obj = [0xaa; 32];
    let mut sm = DeletionStateMachine::new(obj);
    assert_eq!(sm.object(), obj);
    assert_eq!(sm.state(), &DeletionState::Available);

    assert_eq!(
        sm.apply("alice", DeletionAction::Request { request_id: 10 }, &key).unwrap(),
        TransitionOutcome::Applied
    );
    assert_eq!(sm.state(), &DeletionState::DeleteRequested { request_id: 10 });
    assert_eq!(
        sm.apply("alice", DeletionAction::Request { request_id: 10 }, &key).unwrap(),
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

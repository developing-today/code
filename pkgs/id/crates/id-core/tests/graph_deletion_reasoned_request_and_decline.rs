//! Integration tests pinning trusted delivery attestations and authenticated
//! authority decisions on reasoned requests.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::deletion::{
    DeleteRequestEnvelope, DeletionAction, DeletionError, DeletionState, DeletionStateMachine,
    TransitionOutcome, authenticated_actor_id, sign_request_delivery,
};
use p2panda_core::SigningKey;

const OBJECT: [u8; 32] = [0xbb; 32];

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
fn only_a_delivered_signing_key_can_decline_and_reopen_a_request() {
    let delivery = SigningKey::from_bytes(&[1; 32]);
    let requester = SigningKey::from_bytes(&[2; 32]);
    let author = SigningKey::from_bytes(&[3; 32]);
    let admin = SigningKey::from_bytes(&[4; 32]);
    let outsider = SigningKey::from_bytes(&[5; 32]);
    let owner = SigningKey::from_bytes(&[6; 32]);
    let mut sm = DeletionStateMachine::with_delivery_authority(OBJECT, &delivery.verifying_key());
    let authorities = vec![
        *author.verifying_key().as_bytes(),
        *admin.verifying_key().as_bytes(),
    ];

    assert_eq!(
        sm.apply(
            "user",
            reasoned_request(1, "accidental post", authorities.clone(), &delivery),
            &requester,
        )
        .unwrap(),
        TransitionOutcome::Applied
    );
    assert_eq!(
        sm.deliveries(),
        &[DeleteRequestEnvelope {
            request_id: 1,
            reason: "accidental post".to_owned(),
            delivered_to: authorities.clone(),
            delivery_signature: sign_request_delivery(
                OBJECT,
                1,
                "accidental post",
                &authorities,
                &delivery,
            )
            .unwrap(),
        }]
    );

    let before = sm.clone();
    assert_eq!(
        sm.apply(
            &authenticated_actor_id(&outsider.verifying_key()),
            DeletionAction::Decline {
                request_id: 1,
                reason: "not authorized".to_owned(),
            },
            &outsider,
        ),
        Err(DeletionError::UnauthorizedAuthority)
    );
    // A valid delivered signer cannot claim a different actor label either.
    assert_eq!(
        sm.apply(
            "admin",
            DeletionAction::Decline {
                request_id: 1,
                reason: "not authorized".to_owned(),
            },
            &admin,
        ),
        Err(DeletionError::UnauthorizedAuthority)
    );
    assert_eq!(
        sm, before,
        "refused decisions leave state and evidence unchanged"
    );

    assert_eq!(
        sm.apply(
            &authenticated_actor_id(&admin.verifying_key()),
            DeletionAction::Decline {
                request_id: 1,
                reason: "needed for audit".to_owned(),
            },
            &admin,
        )
        .unwrap(),
        TransitionOutcome::Applied
    );
    assert_eq!(sm.state(), &DeletionState::DeleteDeclined { request_id: 1 });
    assert_eq!(
        sm.evidence().last().unwrap().actor,
        authenticated_actor_id(&admin.verifying_key())
    );
    assert_eq!(
        sm.apply(
            &authenticated_actor_id(&admin.verifying_key()),
            DeletionAction::Decline {
                request_id: 1,
                reason: "needed for audit".to_owned(),
            },
            &admin,
        )
        .unwrap(),
        TransitionOutcome::Idempotent
    );

    // A declined request cannot be reopened under its old id, so a stale
    // grant cannot become valid against a new delivery.
    let stale_id = reasoned_request(
        1,
        "replacement delivery",
        vec![*owner.verifying_key().as_bytes()],
        &delivery,
    );
    assert!(matches!(
        sm.apply("user", stale_id, &requester),
        Err(DeletionError::InvalidTransition(_))
    ));

    // A follow-up request uses a new id and freshly attested authority set.
    assert_eq!(
        sm.apply(
            "user",
            reasoned_request(
                2,
                "second appeal",
                vec![*owner.verifying_key().as_bytes()],
                &delivery,
            ),
            &requester,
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

#[test]
fn delivery_attestation_is_required_and_legacy_retry_records_its_envelope() {
    let delivery = SigningKey::from_bytes(&[10; 32]);
    let attacker = SigningKey::from_bytes(&[11; 32]);
    let authority = SigningKey::from_bytes(&[12; 32]);
    let mut without_trust = DeletionStateMachine::new(OBJECT);
    let forged = reasoned_request(
        4,
        "self-delivery",
        vec![*attacker.verifying_key().as_bytes()],
        &attacker,
    );
    assert_eq!(
        without_trust.apply("attacker", forged, &attacker),
        Err(DeletionError::UnauthorizedAuthority)
    );

    let mut sm = DeletionStateMachine::with_delivery_authority(OBJECT, &delivery.verifying_key());
    let requester = SigningKey::from_bytes(&[13; 32]);
    sm.apply(
        "user",
        DeletionAction::Request { request_id: 9 },
        &requester,
    )
    .unwrap();
    let authorities = vec![*authority.verifying_key().as_bytes()];
    let request = reasoned_request(9, "add delivery proof", authorities.clone(), &delivery);
    assert_eq!(
        sm.apply("user", request.clone(), &requester).unwrap(),
        TransitionOutcome::Applied
    );
    assert_eq!(sm.deliveries()[0].delivered_to, authorities);
    assert_eq!(
        sm.evidence().last().unwrap().action,
        "delete_request_delivered"
    );
    assert_eq!(
        sm.apply("user", request, &requester).unwrap(),
        TransitionOutcome::Idempotent
    );
}

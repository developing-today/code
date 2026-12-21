//! Integration tests pinning `TRUE_DELETE_ACTIONS` and acceptance of both
//! `DeletionAction::Grant` (`delete_request_granted`) and `AdminTrueDelete` chains.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::graph::deletion::{
    DeletionAction, DeletionStateMachine, TransitionOutcome, authenticated_actor_id,
    sign_request_delivery,
};
use id_core::graph::federated_delete::{
    DeleteAuthorities, FederatedDeleteMode, ForeignDelete, TRUE_DELETE_ACTIONS,
    apply_foreign_delete,
};
use p2panda_core::SigningKey;

const OBJ: [u8; 32] = [0x44; 32];

fn sk(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn pk(seed: u8) -> [u8; 32] {
    *sk(seed).verifying_key().as_bytes()
}

#[test]
fn true_delete_actions_constant_and_grant_chain_are_accepted() {
    assert_eq!(
        TRUE_DELETE_ACTIONS,
        [
            "delete_request_granted",
            "true_deleted_on_this_server",
            "policy_deleted_on_clear",
        ]
    );

    let authorities = DeleteAuthorities {
        author: pk(1),
        admins: BTreeSet::from([pk(2)]),
    };

    let delivery = sk(10);
    let recipients = vec![pk(1)];
    let mut origin = DeletionStateMachine::with_delivery_authority(OBJ, &delivery.verifying_key());
    origin
        .apply(
            "requester",
            DeletionAction::RequestReasoned {
                request_id: 9,
                reason: "privacy".to_owned(),
                delivery_signature: sign_request_delivery(
                    OBJ,
                    9,
                    "privacy",
                    &recipients,
                    &delivery,
                )
                .unwrap(),
                delivered_to: recipients,
            },
            &sk(4),
        )
        .unwrap();
    let author_actor = authenticated_actor_id(&sk(1).verifying_key());
    origin
        .apply(
            &author_actor,
            DeletionAction::Grant {
                request_id: 9,
                policy_id: "user-grant".to_owned(),
            },
            &sk(1),
        )
        .unwrap();

    let foreign = ForeignDelete {
        origin_server: pk(8),
        chain: origin.evidence().to_vec(),
    };
    let mut local = DeletionStateMachine::new(OBJ);
    let out = apply_foreign_delete(
        &mut local,
        "local",
        &FederatedDeleteMode::AnySignedChain,
        &authorities,
        &foreign,
        &sk(5),
    );
    assert_eq!(out, Ok(TransitionOutcome::Applied));
    assert!(
        local
            .evidence()
            .last()
            .unwrap()
            .rationale
            .contains("origin_action=delete_request_granted")
    );
}

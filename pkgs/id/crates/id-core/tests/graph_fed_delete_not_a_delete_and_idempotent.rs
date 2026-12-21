//! Integration tests pinning `NotADelete` refusal and idempotent replay in
//! `id_core::graph::federated_delete`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::graph::deletion::{
    DeletionAction, DeletionState, DeletionStateMachine, TransitionOutcome, authenticated_actor_id,
    sign_request_delivery,
};
use id_core::graph::federated_delete::{
    DeleteAuthorities, FederatedDeleteMode, FederatedDeleteRefusal, ForeignDelete,
    apply_foreign_delete,
};
use p2panda_core::SigningKey;

const OBJ: [u8; 32] = [0x77; 32];

fn sk(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn pk(seed: u8) -> [u8; 32] {
    *sk(seed).verifying_key().as_bytes()
}

#[test]
fn declined_chain_is_not_a_delete_and_valid_replay_is_idempotent() {
    let authorities = DeleteAuthorities {
        author: pk(1),
        admins: BTreeSet::new(),
    };
    let mode = FederatedDeleteMode::AnySignedChain;

    let delivery = sk(10);
    let recipients = vec![pk(1)];
    let mut declined =
        DeletionStateMachine::with_delivery_authority(OBJ, &delivery.verifying_key());
    declined
        .apply(
            "req",
            DeletionAction::RequestReasoned {
                request_id: 3,
                reason: "r".to_owned(),
                delivery_signature: sign_request_delivery(OBJ, 3, "r", &recipients, &delivery)
                    .unwrap(),
                delivered_to: recipients,
            },
            &sk(4),
        )
        .unwrap();
    let author_actor = authenticated_actor_id(&sk(1).verifying_key());
    declined
        .apply(
            &author_actor,
            DeletionAction::Decline {
                request_id: 3,
                reason: "keep".to_owned(),
            },
            &sk(1),
        )
        .unwrap();

    let not_del = ForeignDelete {
        origin_server: pk(9),
        chain: declined.evidence().to_vec(),
    };
    let mut local = DeletionStateMachine::new(OBJ);
    assert_eq!(
        apply_foreign_delete(&mut local, "srv", &mode, &authorities, &not_del, &sk(5)),
        Err(FederatedDeleteRefusal::NotADelete)
    );
    assert_eq!(local.state(), &DeletionState::Available);

    // Valid delete applied twice returns Applied then Idempotent with 1 local evidence record.
    let mut deleted = DeletionStateMachine::new(OBJ);
    deleted
        .apply(
            "author",
            DeletionAction::AdminTrueDelete {
                policy_id: "p".to_owned(),
                references_override: true,
            },
            &sk(1),
        )
        .unwrap();
    let valid = ForeignDelete {
        origin_server: pk(9),
        chain: deleted.evidence().to_vec(),
    };
    assert_eq!(
        apply_foreign_delete(&mut local, "srv", &mode, &authorities, &valid, &sk(5)),
        Ok(TransitionOutcome::Applied)
    );
    assert_eq!(
        apply_foreign_delete(&mut local, "srv", &mode, &authorities, &valid, &sk(5)),
        Ok(TransitionOutcome::Idempotent)
    );
    assert_eq!(local.evidence().len(), 1);
}

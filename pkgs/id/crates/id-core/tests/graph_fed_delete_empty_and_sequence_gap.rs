//! Integration tests pinning `EmptyChain` and `IncompleteChain` rejections in
//! `id_core::graph::federated_delete`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::graph::deletion::{
    DeletionAction, DeletionState, DeletionStateMachine, sign_request_delivery,
};
use id_core::graph::federated_delete::{
    DeleteAuthorities, FederatedDeleteMode, FederatedDeleteRefusal, ForeignDelete,
    apply_foreign_delete,
};
use p2panda_core::SigningKey;

const OBJ: [u8; 32] = [0x55; 32];

fn sk(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn pk(seed: u8) -> [u8; 32] {
    *sk(seed).verifying_key().as_bytes()
}

#[test]
fn empty_chain_and_sequence_gaps_or_repeats_are_refused() {
    let authorities = DeleteAuthorities {
        author: pk(1),
        admins: BTreeSet::new(),
    };
    let mode = FederatedDeleteMode::AnySignedChain;

    let delivery = sk(10);
    let recipients = vec![pk(1)];
    let mut origin = DeletionStateMachine::with_delivery_authority(OBJ, &delivery.verifying_key());
    origin
        .apply(
            "req",
            DeletionAction::RequestReasoned {
                request_id: 1,
                reason: "r".to_owned(),
                delivery_signature: sign_request_delivery(OBJ, 1, "r", &recipients, &delivery)
                    .unwrap(),
                delivered_to: recipients,
            },
            &sk(4),
        )
        .unwrap();
    origin
        .apply(
            "author",
            DeletionAction::AdminTrueDelete {
                policy_id: "p".to_owned(),
                references_override: true,
            },
            &sk(1),
        )
        .unwrap();
    let full = origin.evidence().to_vec();

    // Empty chain.
    let mut local = DeletionStateMachine::new(OBJ);
    let empty = ForeignDelete {
        origin_server: pk(9),
        chain: vec![],
    };
    assert_eq!(
        apply_foreign_delete(&mut local, "srv", &mode, &authorities, &empty, &sk(5)),
        Err(FederatedDeleteRefusal::EmptyChain)
    );
    assert_eq!(local.state(), &DeletionState::Available);

    // Starts at sequence 2.
    let starts_two = ForeignDelete {
        origin_server: pk(9),
        chain: vec![full[1].clone()],
    };
    assert_eq!(
        apply_foreign_delete(&mut local, "srv", &mode, &authorities, &starts_two, &sk(5)),
        Err(FederatedDeleteRefusal::IncompleteChain {
            expected: 1,
            found: 2,
        })
    );

    // Repeated sequence 1.
    let repeated = ForeignDelete {
        origin_server: pk(9),
        chain: vec![full[0].clone(), full[0].clone()],
    };
    assert_eq!(
        apply_foreign_delete(&mut local, "srv", &mode, &authorities, &repeated, &sk(5)),
        Err(FederatedDeleteRefusal::IncompleteChain {
            expected: 2,
            found: 1,
        })
    );
}

//! Integration tests pinning `WrongObject` and `BadSignature` rejections in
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

const OBJ: [u8; 32] = [0x66; 32];
const OTHER_OBJ: [u8; 32] = [0x67; 32];

fn sk(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn pk(seed: u8) -> [u8; 32] {
    *sk(seed).verifying_key().as_bytes()
}

#[test]
fn wrong_object_and_tampered_signature_are_refused_with_exact_sequence() {
    let authorities = DeleteAuthorities {
        author: pk(1),
        admins: BTreeSet::new(),
    };
    let mode = FederatedDeleteMode::AnySignedChain;

    let mut other_origin = DeletionStateMachine::new(OTHER_OBJ);
    other_origin
        .apply(
            "author",
            DeletionAction::AdminTrueDelete {
                policy_id: "p".to_owned(),
                references_override: true,
            },
            &sk(1),
        )
        .unwrap();
    let wrong_obj = ForeignDelete {
        origin_server: pk(9),
        chain: other_origin.evidence().to_vec(),
    };
    let mut local = DeletionStateMachine::new(OBJ);
    assert_eq!(
        apply_foreign_delete(&mut local, "srv", &mode, &authorities, &wrong_obj, &sk(5)),
        Err(FederatedDeleteRefusal::WrongObject { sequence: 1 })
    );
    assert_eq!(local.state(), &DeletionState::Available);

    // Tampered second record signature reports sequence 2.
    let delivery = sk(10);
    let recipients = vec![pk(1)];
    let mut origin = DeletionStateMachine::with_delivery_authority(OBJ, &delivery.verifying_key());
    origin
        .apply(
            "req",
            DeletionAction::RequestReasoned {
                request_id: 2,
                reason: "ok".to_owned(),
                delivery_signature: sign_request_delivery(OBJ, 2, "ok", &recipients, &delivery)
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
    let mut tampered = ForeignDelete {
        origin_server: pk(9),
        chain: origin.evidence().to_vec(),
    };
    tampered.chain[1].rationale = "tampered".to_owned();
    assert_eq!(
        apply_foreign_delete(&mut local, "srv", &mode, &authorities, &tampered, &sk(5)),
        Err(FederatedDeleteRefusal::BadSignature { sequence: 2 })
    );
    assert_eq!(local.state(), &DeletionState::Available);
}

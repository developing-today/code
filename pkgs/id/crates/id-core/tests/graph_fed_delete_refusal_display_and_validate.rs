//! Integration tests pinning `FederatedDeleteRefusal` Display strings and
//! read-only `validate_foreign_delete` return value.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::graph::deletion::{DeletionAction, DeletionStateMachine};
use id_core::graph::federated_delete::{
    DeleteAuthorities, FederatedDeleteMode, FederatedDeleteRefusal, ForeignDelete,
    validate_foreign_delete,
};
use p2panda_core::SigningKey;

const OBJ: [u8; 32] = [0x88; 32];

fn sk(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn pk(seed: u8) -> [u8; 32] {
    *sk(seed).verifying_key().as_bytes()
}

#[test]
fn refusal_display_messages_and_validate_return_record_are_pinned() {
    let cases = [
        (
            FederatedDeleteRefusal::FederationOff,
            "this server does not accept foreign deletes",
        ),
        (
            FederatedDeleteRefusal::NotACoServer,
            "origin is not a configured co-server",
        ),
        (
            FederatedDeleteRefusal::EmptyChain,
            "foreign delete carries no evidence",
        ),
        (
            FederatedDeleteRefusal::WrongObject { sequence: 2 },
            "evidence 2 names a different object",
        ),
        (
            FederatedDeleteRefusal::IncompleteChain {
                expected: 2,
                found: 4,
            },
            "evidence chain is incomplete: expected sequence 2, found 4",
        ),
        (
            FederatedDeleteRefusal::BadSignature { sequence: 3 },
            "evidence 3 does not verify",
        ),
        (
            FederatedDeleteRefusal::NotADelete,
            "evidence chain does not end in a true delete",
        ),
        (
            FederatedDeleteRefusal::UnauthorizedSigner,
            "the delete is not signed by an accepted authority",
        ),
        (
            FederatedDeleteRefusal::Local("locked".to_owned()),
            "local state refused the delete: locked",
        ),
    ];
    for (err, expected) in cases {
        assert_eq!(err.to_string(), expected);
    }

    let mut origin = DeletionStateMachine::new(OBJ);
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
    let foreign = ForeignDelete {
        origin_server: pk(9),
        chain: origin.evidence().to_vec(),
    };
    let authorities = DeleteAuthorities {
        author: pk(1),
        admins: BTreeSet::new(),
    };
    let record = validate_foreign_delete(
        &OBJ,
        &FederatedDeleteMode::AnySignedChain,
        &authorities,
        &foreign,
    )
    .unwrap();
    assert_eq!(record.sequence, 1);
    assert_eq!(record.action, "true_deleted_on_this_server");
}

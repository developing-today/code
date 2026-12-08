//! Integration tests pinning `FederatedDeleteMode::Off` (default) refusing
//! every foreign delete without touching local `DeletionStateMachine` state.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::graph::deletion::{DeletionAction, DeletionState, DeletionStateMachine};
use id_core::graph::federated_delete::{
    DeleteAuthorities, FederatedDeleteMode, FederatedDeleteRefusal, ForeignDelete,
    apply_foreign_delete,
};
use p2panda_core::SigningKey;

const OBJ: [u8; 32] = [0x11; 32];

fn sk(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn pk(seed: u8) -> [u8; 32] {
    *sk(seed).verifying_key().as_bytes()
}

#[test]
fn off_is_default_and_refuses_author_and_admin_chains_without_mutation() {
    assert_eq!(FederatedDeleteMode::default(), FederatedDeleteMode::Off);
    let authorities = DeleteAuthorities {
        author: pk(1),
        admins: BTreeSet::from([pk(2)]),
    };

    let mut origin = DeletionStateMachine::new(OBJ);
    origin
        .apply(
            "author",
            DeletionAction::AdminTrueDelete {
                policy_id: "p1".to_owned(),
                references_override: true,
            },
            &sk(1),
        )
        .unwrap();

    let foreign = ForeignDelete {
        origin_server: pk(3),
        chain: origin.evidence().to_vec(),
    };
    let mut local = DeletionStateMachine::new(OBJ);
    let res = apply_foreign_delete(
        &mut local,
        "local-srv",
        &FederatedDeleteMode::Off,
        &authorities,
        &foreign,
        &sk(5),
    );
    assert_eq!(res, Err(FederatedDeleteRefusal::FederationOff));
    assert_eq!(local.state(), &DeletionState::Available);
    assert!(local.evidence().is_empty());
}

//! Integration tests pinning `FederatedDeleteMode::AnySignedChain` honoring
//! author/admin deletes and rejecting origin-server or stranger signers.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::graph::deletion::{
    DeletionAction, DeletionState, DeletionStateMachine, TransitionOutcome,
};
use id_core::graph::federated_delete::{
    DeleteAuthorities, FederatedDeleteMode, FederatedDeleteRefusal, ForeignDelete,
    apply_foreign_delete,
};
use p2panda_core::SigningKey;

const OBJ: [u8; 32] = [0x22; 32];

fn sk(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn pk(seed: u8) -> [u8; 32] {
    *sk(seed).verifying_key().as_bytes()
}

fn chain_signed_by(signer: u8) -> ForeignDelete {
    let mut origin = DeletionStateMachine::new(OBJ);
    origin
        .apply(
            "deleter",
            DeletionAction::AdminTrueDelete {
                policy_id: "pol".to_owned(),
                references_override: true,
            },
            &sk(signer),
        )
        .unwrap();
    ForeignDelete {
        origin_server: pk(9),
        chain: origin.evidence().to_vec(),
    }
}

#[test]
fn any_signed_chain_honors_author_and_admin_and_refuses_server_or_stranger() {
    let authorities = DeleteAuthorities {
        author: pk(1),
        admins: BTreeSet::from([pk(2)]),
    };

    for allowed in [1u8, 2u8] {
        let mut local = DeletionStateMachine::new(OBJ);
        let out = apply_foreign_delete(
            &mut local,
            "local-srv",
            &FederatedDeleteMode::AnySignedChain,
            &authorities,
            &chain_signed_by(allowed),
            &sk(5),
        );
        assert_eq!(out, Ok(TransitionOutcome::Applied));
        assert!(matches!(
            local.state(),
            DeletionState::TrueDeletedOnThisServer { .. }
        ));
        let ev = local.evidence().last().unwrap();
        assert_eq!(ev.action, "federated_delete");
        assert_eq!(ev.signer, pk(5));
        assert!(ev.rationale.contains("mode=any-signed-chain"));
        assert!(ev.rationale.contains("chain_len=1"));
        ev.verify().unwrap();
    }

    // Origin server (9) and stranger (4) are refused.
    for rejected in [9u8, 4u8] {
        let mut local = DeletionStateMachine::new(OBJ);
        let out = apply_foreign_delete(
            &mut local,
            "local-srv",
            &FederatedDeleteMode::AnySignedChain,
            &authorities,
            &chain_signed_by(rejected),
            &sk(5),
        );
        assert_eq!(out, Err(FederatedDeleteRefusal::UnauthorizedSigner));
        assert_eq!(local.state(), &DeletionState::Available);
        assert!(local.evidence().is_empty());
    }
}

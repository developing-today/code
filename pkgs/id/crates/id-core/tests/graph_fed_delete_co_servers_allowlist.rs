//! Integration tests pinning `FederatedDeleteMode::CoServers` origin allowlist
//! and signer authorization rules.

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

const OBJ: [u8; 32] = [0x33; 32];

fn sk(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn pk(seed: u8) -> [u8; 32] {
    *sk(seed).verifying_key().as_bytes()
}

fn foreign(origin_seed: u8, signer_seed: u8) -> ForeignDelete {
    let mut origin = DeletionStateMachine::new(OBJ);
    origin
        .apply(
            "deleter",
            DeletionAction::AdminTrueDelete {
                policy_id: "co".to_owned(),
                references_override: true,
            },
            &sk(signer_seed),
        )
        .unwrap();
    ForeignDelete {
        origin_server: pk(origin_seed),
        chain: origin.evidence().to_vec(),
    }
}

#[test]
fn co_servers_mode_checks_origin_allowlist_and_signer_authority() {
    let authorities = DeleteAuthorities {
        author: pk(1),
        admins: BTreeSet::from([pk(2)]),
    };
    let mode = FederatedDeleteMode::CoServers(BTreeSet::from([pk(3)]));

    // Co-server itself (3), author (1), and admin (2) are honored from co-server 3.
    for signer in [3u8, 1u8, 2u8] {
        let mut local = DeletionStateMachine::new(OBJ);
        let out = apply_foreign_delete(
            &mut local,
            "srv",
            &mode,
            &authorities,
            &foreign(3, signer),
            &sk(5),
        );
        assert_eq!(out, Ok(TransitionOutcome::Applied));
        assert!(
            local
                .evidence()
                .last()
                .unwrap()
                .rationale
                .contains("mode=co-servers")
        );
    }

    // Unlisted origin (4) is rejected even if author signed.
    let mut local = DeletionStateMachine::new(OBJ);
    let out = apply_foreign_delete(
        &mut local,
        "srv",
        &mode,
        &authorities,
        &foreign(4, 1),
        &sk(5),
    );
    assert_eq!(out, Err(FederatedDeleteRefusal::NotACoServer));
    assert_eq!(local.state(), &DeletionState::Available);

    // Listed co-server (3) relaying a stranger's (6) signature is rejected.
    let mut local = DeletionStateMachine::new(OBJ);
    let out = apply_foreign_delete(
        &mut local,
        "srv",
        &mode,
        &authorities,
        &foreign(3, 6),
        &sk(5),
    );
    assert_eq!(out, Err(FederatedDeleteRefusal::UnauthorizedSigner));
    assert_eq!(local.state(), &DeletionState::Available);
}

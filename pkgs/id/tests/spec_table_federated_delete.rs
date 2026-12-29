#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Spec-derived table tests for `id_core::graph::federated_delete`.
//!
//! Covers default opt-in federation mode, `TRUE_DELETE_ACTIONS` set,
//! `validate_foreign_delete` mode and empty-chain refusals, and
//! `FederatedDeleteRefusal` display diagnostics.

use std::collections::BTreeSet;

use id_core::graph::federated_delete::{
    DeleteAuthorities, FederatedDeleteMode, FederatedDeleteRefusal, ForeignDelete,
    TRUE_DELETE_ACTIONS, validate_foreign_delete,
};

const OBJ: [u8; 32] = [0x11; 32];
const AUTHOR: [u8; 32] = [0x01; 32];
const ADMIN: [u8; 32] = [0x02; 32];
const CO_SERVER: [u8; 32] = [0x03; 32];
const STRANGER: [u8; 32] = [0x04; 32];

fn authorities() -> DeleteAuthorities {
    DeleteAuthorities {
        author: AUTHOR,
        admins: BTreeSet::from([ADMIN]),
    }
}

#[test]
fn spec_table_defaults_and_true_delete_actions() {
    assert_eq!(FederatedDeleteMode::default(), FederatedDeleteMode::Off);
    assert_eq!(
        TRUE_DELETE_ACTIONS,
        [
            "delete_request_granted",
            "true_deleted_on_this_server",
            "policy_deleted_on_clear",
        ]
    );
}

#[test]
fn spec_table_validate_foreign_delete_mode_and_empty_chain_refusals() {
    let auth = authorities();
    let empty_from_co = ForeignDelete {
        origin_server: CO_SERVER,
        chain: Vec::new(),
    };
    let empty_from_stranger = ForeignDelete {
        origin_server: STRANGER,
        chain: Vec::new(),
    };

    let cases = [
        (
            "mode_off_refuses_co_server",
            FederatedDeleteMode::Off,
            &empty_from_co,
            FederatedDeleteRefusal::FederationOff,
        ),
        (
            "co_servers_refuses_unlisted_origin",
            FederatedDeleteMode::CoServers(BTreeSet::from([CO_SERVER])),
            &empty_from_stranger,
            FederatedDeleteRefusal::NotACoServer,
        ),
        (
            "co_servers_refuses_empty_chain_from_listed_origin",
            FederatedDeleteMode::CoServers(BTreeSet::from([CO_SERVER])),
            &empty_from_co,
            FederatedDeleteRefusal::EmptyChain,
        ),
        (
            "any_signed_chain_refuses_empty_chain",
            FederatedDeleteMode::AnySignedChain,
            &empty_from_stranger,
            FederatedDeleteRefusal::EmptyChain,
        ),
    ];

    for (name, mode, foreign, expected) in cases {
        let err = validate_foreign_delete(&OBJ, &mode, &auth, foreign).unwrap_err();
        assert_eq!(err, expected, "case {name}");
    }
}

#[test]
fn spec_table_refusal_display_messages_are_non_empty_and_distinct() {
    let variants = [
        FederatedDeleteRefusal::FederationOff,
        FederatedDeleteRefusal::NotACoServer,
        FederatedDeleteRefusal::EmptyChain,
        FederatedDeleteRefusal::WrongObject { sequence: 2 },
        FederatedDeleteRefusal::IncompleteChain {
            expected: 1,
            found: 3,
        },
        FederatedDeleteRefusal::BadSignature { sequence: 1 },
        FederatedDeleteRefusal::NotADelete,
        FederatedDeleteRefusal::UnauthorizedSigner,
        FederatedDeleteRefusal::Local("already deleted".to_owned()),
    ];

    let mut rendered = BTreeSet::new();
    for variant in variants {
        let text = variant.to_string();
        assert!(!text.is_empty());
        assert!(rendered.insert(text));
    }
}

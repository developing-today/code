//! Defensive offline-replay verification tests for `id_core::graph::federated_delete`.
//!
//! Covers opt-in `FederatedDeleteMode` (`Off`, `CoServers`, `AnySignedChain`),
//! full chain validation (non-empty, contiguous 1..=N sequence, matching object,
//! Ed25519 signature verification, true-delete tail action, authorized signer),
//! and state-preservation guarantees on `apply_foreign_delete` refusal.
//!
//! Refs #2091.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::graph::deletion::{
    DeletionAction, DeletionEvidence, DeletionState, DeletionStateMachine, TransitionOutcome,
    sign_request_delivery,
};
use id_core::graph::federated_delete::{
    DeleteAuthorities, FederatedDeleteMode, FederatedDeleteRefusal, ForeignDelete,
    TRUE_DELETE_ACTIONS, apply_foreign_delete, validate_foreign_delete,
};
use p2panda_core::SigningKey;

const OBJECT: [u8; 32] = [0x42; 32];

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn pk(seed: u8) -> [u8; 32] {
    *key(seed).verifying_key().as_bytes()
}

fn authorities() -> DeleteAuthorities {
    DeleteAuthorities {
        author: pk(1),
        admins: BTreeSet::from([pk(2)]),
    }
}

fn build_origin_chain(object: [u8; 32], deleter_seed: u8) -> Vec<DeletionEvidence> {
    let delivery = key(10);
    let recipients = vec![pk(1)];
    let mut origin =
        DeletionStateMachine::with_delivery_authority(object, &delivery.verifying_key());
    origin
        .apply(
            "requester",
            DeletionAction::RequestReasoned {
                request_id: 11,
                reason: "offline replay delete test".to_owned(),
                delivery_signature: sign_request_delivery(
                    object,
                    11,
                    "offline replay delete test",
                    &recipients,
                    &delivery,
                )
                .expect("sign delivery"),
                delivered_to: recipients,
            },
            &key(4),
        )
        .expect("request reasoned");
    origin
        .apply(
            "deleter",
            DeletionAction::AdminTrueDelete {
                policy_id: "origin-policy".to_owned(),
                references_override: true,
            },
            &key(deleter_seed),
        )
        .expect("admin true delete");
    origin.evidence().to_vec()
}

#[test]
fn off_mode_refuses_all_foreign_deletes_without_mutating_local_state() {
    assert_eq!(FederatedDeleteMode::default(), FederatedDeleteMode::Off);
    let foreign = ForeignDelete {
        origin_server: pk(3),
        chain: build_origin_chain(OBJECT, 1),
    };

    assert_eq!(
        validate_foreign_delete(&OBJECT, &FederatedDeleteMode::Off, &authorities(), &foreign),
        Err(FederatedDeleteRefusal::FederationOff)
    );

    let mut local = DeletionStateMachine::new(OBJECT);
    let err = apply_foreign_delete(
        &mut local,
        "local-node",
        &FederatedDeleteMode::Off,
        &authorities(),
        &foreign,
        &key(5),
    )
    .expect_err("Off mode must refuse foreign delete");
    assert_eq!(err, FederatedDeleteRefusal::FederationOff);
    assert_eq!(local.state(), &DeletionState::Available);
    assert!(local.evidence().is_empty());
}

#[test]
fn co_servers_mode_enforces_allowlist_and_accepts_co_server_or_author_signer() {
    let mode = FederatedDeleteMode::CoServers(BTreeSet::from([pk(3)]));

    // Non-allowlisted origin server is refused even if author signed the delete.
    let untrusted_origin = ForeignDelete {
        origin_server: pk(9),
        chain: build_origin_chain(OBJECT, 1),
    };
    assert_eq!(
        validate_foreign_delete(&OBJECT, &mode, &authorities(), &untrusted_origin),
        Err(FederatedDeleteRefusal::NotACoServer)
    );

    // Allowlisted co-server signing its own delete is accepted.
    let co_server_signed = ForeignDelete {
        origin_server: pk(3),
        chain: build_origin_chain(OBJECT, 3),
    };
    let tail = validate_foreign_delete(&OBJECT, &mode, &authorities(), &co_server_signed)
        .expect("co-server signed delete must validate");
    assert_eq!(tail.signer, pk(3));

    // Allowlisted co-server relaying a stranger-signed delete is refused.
    let stranger_signed = ForeignDelete {
        origin_server: pk(3),
        chain: build_origin_chain(OBJECT, 4),
    };
    assert_eq!(
        validate_foreign_delete(&OBJECT, &mode, &authorities(), &stranger_signed),
        Err(FederatedDeleteRefusal::UnauthorizedSigner)
    );
}

#[test]
fn any_signed_chain_accepts_author_and_admin_but_refuses_origin_only_signer() {
    let mode = FederatedDeleteMode::AnySignedChain;

    let by_author = ForeignDelete {
        origin_server: pk(9),
        chain: build_origin_chain(OBJECT, 1),
    };
    assert!(validate_foreign_delete(&OBJECT, &mode, &authorities(), &by_author).is_ok());

    let by_admin = ForeignDelete {
        origin_server: pk(9),
        chain: build_origin_chain(OBJECT, 2),
    };
    assert!(validate_foreign_delete(&OBJECT, &mode, &authorities(), &by_admin).is_ok());

    // Origin server itself is neither author nor admin -> UnauthorizedSigner.
    let by_origin = ForeignDelete {
        origin_server: pk(3),
        chain: build_origin_chain(OBJECT, 3),
    };
    assert_eq!(
        validate_foreign_delete(&OBJECT, &mode, &authorities(), &by_origin),
        Err(FederatedDeleteRefusal::UnauthorizedSigner)
    );
}

#[test]
fn empty_gapped_wrong_object_and_tampered_chains_fail_closed() {
    let mode = FederatedDeleteMode::AnySignedChain;

    // Empty chain -> EmptyChain.
    let empty = ForeignDelete {
        origin_server: pk(3),
        chain: Vec::new(),
    };
    assert_eq!(
        validate_foreign_delete(&OBJECT, &mode, &authorities(), &empty),
        Err(FederatedDeleteRefusal::EmptyChain)
    );

    // Chain missing sequence 1 (starts at 2) -> IncompleteChain.
    let full = build_origin_chain(OBJECT, 1);
    let skipped_first = ForeignDelete {
        origin_server: pk(3),
        chain: vec![full[1].clone()],
    };
    assert_eq!(
        validate_foreign_delete(&OBJECT, &mode, &authorities(), &skipped_first),
        Err(FederatedDeleteRefusal::IncompleteChain {
            expected: 1,
            found: 2,
        })
    );

    // Chain for a different object -> WrongObject.
    let other_object = [0x99; 32];
    let wrong_obj = ForeignDelete {
        origin_server: pk(3),
        chain: build_origin_chain(other_object, 1),
    };
    assert_eq!(
        validate_foreign_delete(&OBJECT, &mode, &authorities(), &wrong_obj),
        Err(FederatedDeleteRefusal::WrongObject { sequence: 1 })
    );

    // Tampered rationale invalidates Ed25519 signature -> BadSignature.
    let mut tampered_chain = full;
    tampered_chain[1].rationale.push_str("-tampered");
    let tampered = ForeignDelete {
        origin_server: pk(3),
        chain: tampered_chain,
    };
    assert_eq!(
        validate_foreign_delete(&OBJECT, &mode, &authorities(), &tampered),
        Err(FederatedDeleteRefusal::BadSignature { sequence: 2 })
    );
}

#[test]
fn non_delete_tail_is_refused_and_true_delete_actions_are_stable() {
    assert_eq!(
        TRUE_DELETE_ACTIONS,
        [
            "delete_request_granted",
            "true_deleted_on_this_server",
            "policy_deleted_on_clear",
        ]
    );

    // Chain containing only the initial request (no true-delete record) -> NotADelete.
    let only_request = vec![build_origin_chain(OBJECT, 1)[0].clone()];
    let foreign = ForeignDelete {
        origin_server: pk(3),
        chain: only_request,
    };
    assert_eq!(
        validate_foreign_delete(
            &OBJECT,
            &FederatedDeleteMode::AnySignedChain,
            &authorities(),
            &foreign,
        ),
        Err(FederatedDeleteRefusal::NotADelete)
    );
}

#[test]
fn apply_foreign_delete_records_local_signed_audit_trail_on_success() {
    let mode = FederatedDeleteMode::CoServers(BTreeSet::from([pk(3)]));
    let foreign = ForeignDelete {
        origin_server: pk(3),
        chain: build_origin_chain(OBJECT, 1),
    };

    let mut local = DeletionStateMachine::new(OBJECT);
    let outcome = apply_foreign_delete(
        &mut local,
        "local-federation-worker",
        &mode,
        &authorities(),
        &foreign,
        &key(5),
    )
    .expect("valid co-server delete must apply");

    assert!(matches!(outcome, TransitionOutcome::Applied { .. }));
    assert_eq!(local.evidence().len(), 1);
    let ev = &local.evidence()[0];
    assert!(ev.verify().is_ok());
    assert!(ev.rationale.contains("mode=co-servers"));
    assert!(ev.rationale.contains("chain_len=2"));
}


// ---- fix-forward r11 content-compare union (published/offline-replay-graph-federated-delete-20261225-173650z-v1) ----
// Assertions unique to this generation, composed onto the generation
// already on main; main's items above are untouched. Provenance:
// run-2026-12-22-aggregate/compare_cc_r11.json + analyze_cc_r11.json.

#[test]
fn off_mode_refuses_all_foreign_deletes_without_mutating_local_state_cc11() {
    assert_eq!(FederatedDeleteMode::default(), FederatedDeleteMode::Off);
    let foreign = ForeignDelete {
        origin_server: pk(3),
        chain: build_origin_chain(OBJECT, 1),
    };

    assert_eq!(
        validate_foreign_delete(&OBJECT, &FederatedDeleteMode::Off, &authorities(), &foreign),
        Err(FederatedDeleteRefusal::FederationOff)
    );

    let mut local = DeletionStateMachine::new(OBJECT);
    let err = apply_foreign_delete(
        &mut local,
        "local-node",
        &FederatedDeleteMode::Off,
        &authorities(),
        &foreign,
        &key(5),
    )
    .expect_err("Off mode must refuse foreign delete");
    assert_eq!(err, FederatedDeleteRefusal::FederationOff);
    assert_eq!(local.state(), &DeletionState::Available);
    assert!(local.evidence().is_empty());
}

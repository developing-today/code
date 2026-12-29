//! Opt-in federated delete acceptance (#2091 piece 3, the owner decision on
//! #185).
//!
//! A delete made on another server reaches this one as that server's full
//! signed evidence chain for the object. Whether it is honored here is the
//! local server owner's choice, never a protocol default:
//!
//! - [`FederatedDeleteMode::Off`] (the default) honors no foreign delete.
//! - [`FederatedDeleteMode::CoServers`] replicates deletes from the named
//!   federated co-servers: the chain must come from one of them, and its
//!   delete must be signed by that co-server or by the object's author or
//!   admins.
//! - [`FederatedDeleteMode::AnySignedChain`] accepts a delete from any
//!   server, provided the delete is signed by the object's author or admins.
//!
//! In every mode the whole chain must validate: every record verifies, all
//! of them name this object, their sequence runs 1, 2, 3, … with no gap or
//! repeat, and the last record is a true delete. An invalid or incomplete
//! chain is refused without touching local state or evidence. An honored
//! delete is recorded as this server's own signed `federated_delete`
//! evidence, naming the origin server, the delete's signer and the chain
//! length, so the local audit trail shows why the bytes went away.

use std::collections::BTreeSet;
use std::fmt;

use p2panda_core::SigningKey;

use super::deletion::{DeletionEvidence, DeletionStateMachine, TransitionOutcome};

/// Evidence actions that record a true delete on the originating server.
pub const TRUE_DELETE_ACTIONS: [&str; 3] = [
    "delete_request_granted",
    "true_deleted_on_this_server",
    "policy_deleted_on_clear",
];

/// The local server owner's choice for foreign deletes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum FederatedDeleteMode {
    /// Honor no foreign delete. The default: federation of deletes is
    /// opt-in per server owner.
    #[default]
    Off,
    /// Replicate deletes from these federated co-servers (their signing
    /// keys).
    CoServers(BTreeSet<[u8; 32]>),
    /// Accept a delete from any server when the author or an admin signed
    /// it and the full chain validates.
    AnySignedChain,
}

impl FederatedDeleteMode {
    const fn label(&self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::CoServers(_) => "co-servers",
            Self::AnySignedChain => "any-signed-chain",
        }
    }
}

/// Who may sign a delete of this object, from this server's verified view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeleteAuthorities {
    /// The object's author.
    pub author: [u8; 32],
    /// The object's group admins.
    pub admins: BTreeSet<[u8; 32]>,
}

impl DeleteAuthorities {
    fn contains(&self, key: &[u8; 32]) -> bool {
        self.author == *key || self.admins.contains(key)
    }
}

/// A delete arriving from another server: its signing key and the full
/// evidence chain it holds for the object, in sequence order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForeignDelete {
    /// The originating server's signing key.
    pub origin_server: [u8; 32],
    /// The originating server's evidence for the object, sequence 1 first.
    pub chain: Vec<DeletionEvidence>,
}

/// Why a foreign delete was not honored. None of these change local state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FederatedDeleteRefusal {
    /// This server does not accept foreign deletes.
    FederationOff,
    /// Co-server mode, and the origin is not a configured co-server.
    NotACoServer,
    /// The chain carries no evidence.
    EmptyChain,
    /// A record names a different object.
    WrongObject {
        /// Sequence of the record that names a different object.
        sequence: u64,
    },
    /// The sequence has a gap, a repeat, or does not start at 1.
    IncompleteChain {
        /// The sequence number the chain required at this position.
        expected: u64,
        /// The sequence number the record actually carried.
        found: u64,
    },
    /// A record's signature does not verify.
    BadSignature {
        /// Sequence of the record whose signature does not verify.
        sequence: u64,
    },
    /// The last record is not a true delete.
    NotADelete,
    /// The delete was not signed by anyone this mode accepts.
    UnauthorizedSigner,
    /// The local state machine refused the transition.
    Local(String),
}

impl fmt::Display for FederatedDeleteRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::FederationOff => f.write_str("this server does not accept foreign deletes"),
            Self::NotACoServer => f.write_str("origin is not a configured co-server"),
            Self::EmptyChain => f.write_str("foreign delete carries no evidence"),
            Self::WrongObject { sequence } => {
                write!(f, "evidence {sequence} names a different object")
            }
            Self::IncompleteChain { expected, found } => write!(
                f,
                "evidence chain is incomplete: expected sequence {expected}, found {found}"
            ),
            Self::BadSignature { sequence } => {
                write!(f, "evidence {sequence} does not verify")
            }
            Self::NotADelete => f.write_str("evidence chain does not end in a true delete"),
            Self::UnauthorizedSigner => {
                f.write_str("the delete is not signed by an accepted authority")
            }
            Self::Local(problem) => write!(f, "local state refused the delete: {problem}"),
        }
    }
}

impl std::error::Error for FederatedDeleteRefusal {}

/// Check a foreign delete against `mode` and `authorities` without applying
/// it. Returns the record that carries the delete.
pub fn validate_foreign_delete<'a>(
    object: &[u8; 32],
    mode: &FederatedDeleteMode,
    authorities: &DeleteAuthorities,
    foreign: &'a ForeignDelete,
) -> Result<&'a DeletionEvidence, FederatedDeleteRefusal> {
    match mode {
        FederatedDeleteMode::Off => return Err(FederatedDeleteRefusal::FederationOff),
        FederatedDeleteMode::CoServers(servers) if !servers.contains(&foreign.origin_server) => {
            return Err(FederatedDeleteRefusal::NotACoServer);
        }
        _ => {}
    }
    let Some(last) = foreign.chain.last() else {
        return Err(FederatedDeleteRefusal::EmptyChain);
    };
    for (expected, record) in (1_u64..).zip(&foreign.chain) {
        if record.sequence != expected {
            return Err(FederatedDeleteRefusal::IncompleteChain {
                expected,
                found: record.sequence,
            });
        }
        if record.object != *object {
            return Err(FederatedDeleteRefusal::WrongObject {
                sequence: record.sequence,
            });
        }
        if record.verify().is_err() {
            return Err(FederatedDeleteRefusal::BadSignature {
                sequence: record.sequence,
            });
        }
    }
    if !TRUE_DELETE_ACTIONS.contains(&last.action.as_str()) {
        return Err(FederatedDeleteRefusal::NotADelete);
    }
    let signer_ok = authorities.contains(&last.signer)
        || (matches!(mode, FederatedDeleteMode::CoServers(_))
            && last.signer == foreign.origin_server);
    if !signer_ok {
        return Err(FederatedDeleteRefusal::UnauthorizedSigner);
    }
    Ok(last)
}

/// Honor a foreign delete under the local owner's `mode`, recording it as
/// this server's own signed `federated_delete` evidence. A refused delete
/// leaves `state` exactly as it was.
pub fn apply_foreign_delete(
    state: &mut DeletionStateMachine,
    actor: &str,
    mode: &FederatedDeleteMode,
    authorities: &DeleteAuthorities,
    foreign: &ForeignDelete,
    key: &SigningKey,
) -> Result<TransitionOutcome, FederatedDeleteRefusal> {
    let delete = validate_foreign_delete(&state.object(), mode, authorities, foreign)?;
    let rationale = format!(
        "mode={};origin={};signer={};origin_action={};chain_len={}",
        mode.label(),
        crate::hex::hex_encode(&foreign.origin_server),
        crate::hex::hex_encode(&delete.signer),
        delete.action,
        foreign.chain.len(),
    );
    state
        .apply_federated_delete(actor, &rationale, key)
        .map_err(|e| FederatedDeleteRefusal::Local(e.to_string()))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::{
        DeleteAuthorities, FederatedDeleteMode, FederatedDeleteRefusal, ForeignDelete,
        TRUE_DELETE_ACTIONS, apply_foreign_delete,
    };
    use crate::graph::deletion::{
        DeletionAction, DeletionState, DeletionStateMachine, TransitionOutcome,
        sign_request_delivery,
    };
    use p2panda_core::SigningKey;
    use proptest::prelude::*;
    use std::collections::BTreeSet;

    const OBJECT: [u8; 32] = [9; 32];

    fn key(seed: u8) -> SigningKey {
        SigningKey::from_bytes(&[seed; 32])
    }

    fn pk(seed: u8) -> [u8; 32] {
        *key(seed).verifying_key().as_bytes()
    }

    /// Author = key 1, admin = key 2, co-server = key 3, stranger = key 4,
    /// local server = key 5.
    fn authorities() -> DeleteAuthorities {
        DeleteAuthorities {
            author: pk(1),
            admins: BTreeSet::from([pk(2)]),
        }
    }

    /// The origin server's chain: a reasoned request, then a delete by
    /// `deleter` (an admin true delete).
    fn origin_chain(deleter: u8) -> Vec<crate::graph::deletion::DeletionEvidence> {
        let delivery = key(10);
        let recipient = vec![pk(1)];
        let mut origin =
            DeletionStateMachine::with_delivery_authority(OBJECT, &delivery.verifying_key());
        origin
            .apply(
                "requester",
                DeletionAction::RequestReasoned {
                    request_id: 7,
                    reason: "posted by mistake".to_owned(),
                    delivery_signature: sign_request_delivery(
                        OBJECT,
                        7,
                        "posted by mistake",
                        &recipient,
                        &delivery,
                    )
                    .unwrap(),
                    delivered_to: recipient,
                },
                &key(4),
            )
            .unwrap();
        origin
            .apply(
                "deleter",
                DeletionAction::AdminTrueDelete {
                    policy_id: "origin-policy".to_owned(),
                    references_override: true,
                },
                &key(deleter),
            )
            .unwrap();
        origin.evidence().to_vec()
    }

    fn foreign(origin: u8, deleter: u8) -> ForeignDelete {
        ForeignDelete {
            origin_server: pk(origin),
            chain: origin_chain(deleter),
        }
    }

    fn apply(
        mode: &FederatedDeleteMode,
        foreign: &ForeignDelete,
    ) -> (
        DeletionStateMachine,
        Result<TransitionOutcome, FederatedDeleteRefusal>,
    ) {
        let mut state = DeletionStateMachine::new(OBJECT);
        let out = apply_foreign_delete(
            &mut state,
            "local-server",
            mode,
            &authorities(),
            foreign,
            &key(5),
        );
        (state, out)
    }

    fn assert_untouched(state: &DeletionStateMachine) {
        assert_eq!(state.state(), &DeletionState::Available);
        assert_eq!(state.evidence(), []);
    }

    #[test]
    fn default_mode_honors_no_foreign_delete() {
        assert!(TRUE_DELETE_ACTIONS.contains(&"delete_request_granted"));
        assert_eq!(FederatedDeleteMode::default(), FederatedDeleteMode::Off);
        let (state, out) = apply(&FederatedDeleteMode::Off, &foreign(9, 1));
        assert_eq!(out, Err(FederatedDeleteRefusal::FederationOff));
        assert_untouched(&state);
    }

    #[test]
    fn an_author_signed_delete_from_any_server_is_honored_and_recorded() {
        let (state, out) = apply(&FederatedDeleteMode::AnySignedChain, &foreign(9, 1));
        assert_eq!(out, Ok(TransitionOutcome::Applied));
        assert!(matches!(
            state.state(),
            DeletionState::TrueDeletedOnThisServer { .. }
        ));
        let evidence = state.evidence().last().expect("local evidence");
        assert_eq!(evidence.action, "federated_delete");
        assert_eq!(evidence.signer, pk(5));
        assert!(evidence.rationale.contains("mode=any-signed-chain"));
        assert!(
            evidence
                .rationale
                .contains(&format!("signer={}", crate::hex::hex_encode(&pk(1))))
        );
        assert!(evidence.rationale.contains("chain_len=2"));
        evidence.verify().expect("local evidence verifies");

        // An admin-signed delete is honored the same way.
        let (_, out) = apply(&FederatedDeleteMode::AnySignedChain, &foreign(9, 2));
        assert_eq!(out, Ok(TransitionOutcome::Applied));
    }

    #[test]
    fn any_signed_chain_refuses_a_server_signed_delete() {
        // The origin server itself signed the delete: not the author or an
        // admin, so the any-server mode does not honor it.
        let (state, out) = apply(&FederatedDeleteMode::AnySignedChain, &foreign(3, 3));
        assert_eq!(out, Err(FederatedDeleteRefusal::UnauthorizedSigner));
        assert_untouched(&state);
    }

    #[test]
    fn co_servers_replicate_their_own_deletes_and_nobody_elses() {
        let mode = FederatedDeleteMode::CoServers(BTreeSet::from([pk(3)]));
        let (_, out) = apply(&mode, &foreign(3, 3));
        assert_eq!(out, Ok(TransitionOutcome::Applied));
        let (_, out) = apply(&mode, &foreign(3, 1));
        assert_eq!(out, Ok(TransitionOutcome::Applied));

        let (state, out) = apply(&mode, &foreign(4, 4));
        assert_eq!(out, Err(FederatedDeleteRefusal::NotACoServer));
        assert_untouched(&state);
        // A co-server relaying a stranger's delete is still refused.
        let (state, out) = apply(&mode, &foreign(3, 4));
        assert_eq!(out, Err(FederatedDeleteRefusal::UnauthorizedSigner));
        assert_untouched(&state);
    }

    #[test]
    fn invalid_or_incomplete_chains_are_refused() {
        let mode = FederatedDeleteMode::AnySignedChain;

        let mut missing_first = foreign(9, 1);
        missing_first.chain.remove(0);
        let (state, out) = apply(&mode, &missing_first);
        assert_eq!(
            out,
            Err(FederatedDeleteRefusal::IncompleteChain {
                expected: 1,
                found: 2
            })
        );
        assert_untouched(&state);

        let mut empty = foreign(9, 1);
        empty.chain.clear();
        assert_eq!(
            apply(&mode, &empty).1,
            Err(FederatedDeleteRefusal::EmptyChain)
        );

        let mut tampered = foreign(9, 1);
        tampered.chain[0].rationale = "edited".to_owned();
        assert_eq!(
            apply(&mode, &tampered).1,
            Err(FederatedDeleteRefusal::BadSignature { sequence: 1 })
        );

        let mut other_object = foreign(9, 1);
        other_object.chain = {
            let mut s = DeletionStateMachine::new([8; 32]);
            s.apply(
                "deleter",
                DeletionAction::AdminTrueDelete {
                    policy_id: "p".to_owned(),
                    references_override: true,
                },
                &key(1),
            )
            .unwrap();
            s.evidence().to_vec()
        };
        assert_eq!(
            apply(&mode, &other_object).1,
            Err(FederatedDeleteRefusal::WrongObject { sequence: 1 })
        );

        let mut not_deleted = foreign(9, 1);
        not_deleted.chain.pop();
        assert_eq!(
            apply(&mode, &not_deleted).1,
            Err(FederatedDeleteRefusal::NotADelete)
        );
    }

    #[test]
    fn a_replayed_foreign_delete_is_idempotent() {
        let mut state = DeletionStateMachine::new(OBJECT);
        let mode = FederatedDeleteMode::AnySignedChain;
        let f = foreign(9, 1);
        for expected in [TransitionOutcome::Applied, TransitionOutcome::Idempotent] {
            let out = apply_foreign_delete(
                &mut state,
                "local-server",
                &mode,
                &authorities(),
                &f,
                &key(5),
            );
            assert_eq!(out, Ok(expected));
        }
        assert_eq!(state.evidence().len(), 1);
    }

    proptest! {
        // Oracle: #2091 — a foreign delete whose chain has any record cut
        // out is never honored, in any mode.
        #[test]
        fn a_chain_with_a_record_removed_is_never_honored(
            cut in 0_usize..2,
            co in any::<bool>(),
        ) {
            let mode = if co {
                FederatedDeleteMode::CoServers(BTreeSet::from([pk(3)]))
            } else {
                FederatedDeleteMode::AnySignedChain
            };
            let mut f = foreign(3, 1);
            f.chain.remove(cut);
            let (state, out) = apply(&mode, &f);
            prop_assert!(out.is_err());
            prop_assert_eq!(state.state(), &DeletionState::Available);
            prop_assert!(state.evidence().is_empty());
        }
    }
}

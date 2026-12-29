//! Integration tests pinning `id_core::membership::gate::admit` rejecting
//! operations whose target group is absent at their dependencies.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::membership::gate::{Admission, Rejection, admit};
use id_core::membership::{AuthId, AuthOperation, Graph};
use p2panda_auth::Access;
use p2panda_auth::group::{GroupAction, GroupMember};
use p2panda_core::Hash;

const fn key(n: u8) -> AuthId {
    AuthId::Key([n; 32])
}

fn group(n: u8) -> AuthId {
    AuthId::Group(Hash::digest([n]))
}

#[test]
fn non_create_on_absent_group_rejected_and_on_present_group_admitted() {
    let create = AuthOperation {
        id: Hash::digest([10]),
        author: key(1),
        authorization_actor: None,
        dependencies: vec![],
        group_id: group(10),
        action: GroupAction::Create {
            initial_members: vec![(GroupMember::Individual(key(1)), Access::manage())],
        },
    };
    let state = Graph::process(Graph::init(), &create).unwrap();

    let absent_op = AuthOperation {
        id: Hash::digest([11]),
        author: key(1),
        authorization_actor: None,
        dependencies: vec![Hash::digest([10])],
        group_id: group(99),
        action: GroupAction::Add {
            member: GroupMember::Individual(key(2)),
            access: Access::read(),
        },
    };
    assert_eq!(
        admit(&state, &absent_op),
        Admission::Reject(Rejection::GroupAbsent)
    );

    let present_op = AuthOperation {
        id: Hash::digest([12]),
        author: key(1),
        authorization_actor: None,
        dependencies: vec![Hash::digest([10])],
        group_id: group(10),
        action: GroupAction::Add {
            member: GroupMember::Individual(key(2)),
            access: Access::read(),
        },
    };
    assert_eq!(admit(&state, &present_op), Admission::Admit);
}

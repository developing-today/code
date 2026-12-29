//! Integration tests pinning `id_core::membership::gate::admit` rejecting
//! direct and transitive sequential creates with `Rejection::GroupExists`.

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
fn direct_and_transitive_sequential_creates_are_rejected_with_group_exists() {
    let standing = AuthOperation {
        id: Hash::digest([10]),
        author: key(1),
        authorization_actor: None,
        dependencies: vec![],
        group_id: group(40),
        action: GroupAction::Create {
            initial_members: vec![(GroupMember::Individual(key(1)), Access::manage())],
        },
    };
    let add = AuthOperation {
        id: Hash::digest([11]),
        author: key(1),
        authorization_actor: None,
        dependencies: vec![Hash::digest([10])],
        group_id: group(40),
        action: GroupAction::Add {
            member: GroupMember::Individual(key(2)),
            access: Access::read(),
        },
    };
    let state = Graph::process(Graph::init(), &standing).unwrap();
    let state = Graph::process(state, &add).unwrap();

    // Direct dependency on standing create.
    let direct = AuthOperation {
        id: Hash::digest([12]),
        author: key(2),
        authorization_actor: None,
        dependencies: vec![Hash::digest([10])],
        group_id: group(40),
        action: GroupAction::Create {
            initial_members: vec![(GroupMember::Individual(key(2)), Access::manage())],
        },
    };
    assert_eq!(
        admit(&state, &direct),
        Admission::Reject(Rejection::GroupExists)
    );

    // Transitive dependency via `add`.
    let transitive = AuthOperation {
        id: Hash::digest([13]),
        author: key(2),
        authorization_actor: None,
        dependencies: vec![Hash::digest([11])],
        group_id: group(40),
        action: GroupAction::Create {
            initial_members: vec![(GroupMember::Individual(key(2)), Access::manage())],
        },
    };
    assert_eq!(
        admit(&state, &transitive),
        Admission::Reject(Rejection::GroupExists)
    );
}

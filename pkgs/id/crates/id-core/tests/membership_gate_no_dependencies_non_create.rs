//! Integration tests pinning `id_core::membership::gate::admit` rejecting
//! every non-create `GroupAction` variant with empty dependencies.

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
fn all_non_create_actions_without_dependencies_are_rejected() {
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

    let actions = [
        GroupAction::Add {
            member: GroupMember::Individual(key(2)),
            access: Access::read(),
        },
        GroupAction::Remove {
            member: GroupMember::Individual(key(1)),
        },
        GroupAction::Promote {
            member: GroupMember::Individual(key(2)),
            access: Access::write(),
        },
        GroupAction::Demote {
            member: GroupMember::Individual(key(1)),
            access: Access::read(),
        },
    ];

    for (idx, action) in actions.into_iter().enumerate() {
        let op = AuthOperation {
            id: Hash::digest([30 + u8::try_from(idx).unwrap()]),
            author: key(1),
            authorization_actor: None,
            dependencies: vec![],
            group_id: group(10),
            action,
        };
        assert_eq!(
            admit(&state, &op),
            Admission::Reject(Rejection::NoDependencies)
        );
    }
}

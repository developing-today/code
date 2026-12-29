//! Integration tests pinning `id_core::membership::gate::admit` returning
//! `Admission::Displace` for concurrent creates of one group in both ID orders.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::membership::gate::{Admission, admit};
use id_core::membership::{AuthId, AuthOperation, Graph};
use p2panda_auth::Access;
use p2panda_auth::group::{GroupAction, GroupMember};
use p2panda_core::Hash;

const fn key(n: u8) -> AuthId {
    AuthId::Key([n; 32])
}

fn create_named(id: u8, group_n: u8, member: u8) -> AuthOperation {
    AuthOperation {
        id: Hash::digest([id]),
        author: key(member),
        authorization_actor: None,
        dependencies: vec![],
        group_id: AuthId::Group(Hash::digest([group_n])),
        action: GroupAction::Create {
            initial_members: vec![(GroupMember::Individual(key(member)), Access::manage())],
        },
    }
}

#[test]
fn concurrent_create_always_displaces_standing_create_regardless_of_id_order() {
    let (small, large) = if Hash::digest([51]) < Hash::digest([52]) {
        (51, 52)
    } else {
        (52, 51)
    };

    let state_small = Graph::process(Graph::init(), &create_named(small, 77, 1)).unwrap();
    assert_eq!(
        admit(&state_small, &create_named(large, 77, 2)),
        Admission::Displace(Hash::digest([small]))
    );

    let state_large = Graph::process(Graph::init(), &create_named(large, 77, 2)).unwrap();
    assert_eq!(
        admit(&state_large, &create_named(small, 77, 1)),
        Admission::Displace(Hash::digest([large]))
    );
}

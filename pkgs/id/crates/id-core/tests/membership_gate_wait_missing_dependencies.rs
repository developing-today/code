//! ABI.md drift-audit note (2027-01-01): pure Rust host-side integration test.
//! Verifies `id_core::membership::gate::admit` missing-dependency wait behavior
//! only; defines no `wasm32` `web_*` exports, `plaza_*` guest ABI v1 symbols,
//! or `roc_init`/`roc_update`/`roc_view` native stdio callbacks.
//! Integration tests pinning `id_core::membership::gate::admit` returning
//! `Admission::Wait` for missing dependencies and taking precedence over
//! group-existence checks.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::membership::gate::{Admission, admit};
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
fn missing_dependencies_return_wait_in_declared_order() {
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

    let add = AuthOperation {
        id: Hash::digest([20]),
        author: key(1),
        authorization_actor: None,
        dependencies: vec![Hash::digest([10]), Hash::digest([91]), Hash::digest([92])],
        group_id: group(10),
        action: GroupAction::Add {
            member: GroupMember::Individual(key(2)),
            access: Access::read(),
        },
    };
    assert_eq!(
        admit(&state, &add),
        Admission::Wait(vec![Hash::digest([91]), Hash::digest([92])])
    );

    // Missing dependencies on a create also wait rather than reject/displace.
    let waiting_create = AuthOperation {
        id: Hash::digest([21]),
        author: key(1),
        authorization_actor: None,
        dependencies: vec![Hash::digest([99])],
        group_id: group(10),
        action: GroupAction::Create {
            initial_members: vec![(GroupMember::Individual(key(1)), Access::manage())],
        },
    };
    assert_eq!(
        admit(&state, &waiting_create),
        Admission::Wait(vec![Hash::digest([99])])
    );
}

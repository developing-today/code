//! Integration tests pinning `id_core::membership::gate::admit` for fresh
//! `GroupAction::Create` and standing-create replay.
//!
//! ABI.md drift audit (Run 20270101-093018, base e3eccc0800bc):
//! Pure Rust `id-core` integration test suite for `membership::gate::admit`;
//! no `extern "C"`, `#[no_mangle]`, or Roc host/WASM linear-memory FFI
//! surface is exercised or exposed here.
//! Verified against `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`,
//! `pkgs/id/examples/roc-web-wasm/platform.roc`, and
//! `pkgs/id/examples/roc-stdio/platform.roc` (0 ABI drift; Refs #20792, #20785).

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

fn create_op(id: u8, group_n: u8, members: &[u8]) -> AuthOperation {
    AuthOperation {
        id: Hash::digest([id]),
        author: key(1),
        authorization_actor: None,
        dependencies: vec![],
        group_id: group(group_n),
        action: GroupAction::Create {
            initial_members: members
                .iter()
                .map(|m| (GroupMember::Individual(key(*m)), Access::manage()))
                .collect(),
        },
    }
}

#[test]
fn fresh_create_and_same_standing_create_id_are_admitted() {
    let op = create_op(10, 10, &[1, 2]);
    let empty = Graph::init();
    assert_eq!(admit(&empty, &op), Admission::Admit);

    let after_create = Graph::process(empty, &op).unwrap();
    assert_eq!(admit(&after_create, &op), Admission::Admit);
}

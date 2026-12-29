//! Integration tests for `id_core::membership` historical position queries
//! and shared membership variants (`Refs #20792`, `Refs #20785`).
//!
//! ABI drift audit note: this suite exercises host-side membership state in
//! `pkgs/id/crates/id-core/src/membership/mod.rs` and
//! `pkgs/id/crates/id-core/src/membership/layer.rs` (`Membership`,
//! `CausalEvent`, `AuthId`, `Role`, `MembershipError`). It runs strictly on
//! the Rust host layer above the Wasm32 guest ABI defined in
//! `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-world/platform.roc`, and
//! `pkgs/id/crates/id-worlds/src/sandbox.rs`, with no guest FFI or Roc
//! platform binding drift.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::membership::{AuthId, CausalEvent, Membership, MembershipError, Role};
use p2panda_auth::Access;
use p2panda_auth::group::{GroupAction, GroupMember};
use p2panda_core::Hash;

fn id(n: u8) -> Hash {
    Hash::digest([n])
}

#[test]
fn historical_position_queries_match_shared_variants_and_skip_group_members() {
    let mut layer = Membership::new();
    let sub_group = id(90);
    let g = id(1);

    layer
        .receive(CausalEvent {
            id: sub_group,
            after: Vec::new(),
            role: Role::Auth {
                author: [9; 32],
                authorization_actor: None,
                group: None,
                action: GroupAction::Create {
                    initial_members: vec![(
                        GroupMember::Individual(AuthId::Key([9; 32])),
                        Access::manage(),
                    )],
                },
            },
        })
        .unwrap();

    layer
        .receive(CausalEvent {
            id: g,
            after: vec![sub_group],
            role: Role::Auth {
                author: [1; 32],
                authorization_actor: None,
                group: None,
                action: GroupAction::Create {
                    initial_members: vec![
                        (
                            GroupMember::Individual(AuthId::Key([1; 32])),
                            Access::manage(),
                        ),
                        (GroupMember::Group(AuthId::Group(sub_group)), Access::read()),
                    ],
                },
            },
        })
        .unwrap();

    let add_ev = id(2);
    layer
        .receive(CausalEvent {
            id: add_ev,
            after: vec![g],
            role: Role::Auth {
                author: [1; 32],
                authorization_actor: None,
                group: Some(g),
                action: GroupAction::Add {
                    member: GroupMember::Individual(AuthId::Key([2; 32])),
                    access: Access::write(),
                },
            },
        })
        .unwrap();

    // At create position g: only key [1; 32] is a key member (sub_group skipped).
    assert!(layer.is_member_at([1; 32], g, &[g]).unwrap());
    assert!(!layer.is_member_at([2; 32], g, &[g]).unwrap());
    assert_eq!(
        layer.access_at_position(&[g], g, [1; 32]).unwrap(),
        Some(Access::manage())
    );
    assert_eq!(
        layer.access_at_position_shared(&[g], g, [1; 32]).unwrap(),
        Some(Access::manage())
    );
    assert_eq!(layer.managers_at_position(&[g], g).unwrap(), vec![[1; 32]]);
    let at_g = layer.members_at_position(&[g], g).unwrap();
    assert_eq!(at_g, vec![([1; 32], Access::manage())]);
    assert_eq!(layer.members_at_position_shared(&[g], g).unwrap(), at_g);

    // At add_ev position: keys [1; 32] and [2; 32] are sorted by key.
    let at_add = layer.members_at_position(&[add_ev], g).unwrap();
    assert_eq!(
        at_add,
        vec![([1; 32], Access::manage()), ([2; 32], Access::write())]
    );
    assert_eq!(
        layer.members_at_position_shared(&[add_ev], g).unwrap(),
        at_add
    );

    // Unknown causal hash yields MembershipError::Frontier.
    assert!(matches!(
        layer.access_at_position(&[id(250)], g, [1; 32]),
        Err(MembershipError::Frontier(_))
    ));
}

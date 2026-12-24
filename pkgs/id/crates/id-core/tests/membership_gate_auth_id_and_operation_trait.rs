//! Integration tests pinning `id_core::membership::{AuthId, AuthOperation}`
//! ordering, Display formatting, and `Operation` trait getters.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::membership::{AuthId, AuthOperation};
use p2panda_auth::Access;
use p2panda_auth::group::{GroupAction, GroupMember};
use p2panda_auth::traits::Operation;
use p2panda_core::Hash;

#[test]
fn auth_id_key_sorts_before_group_and_formats_prefixed_display() {
    let k = AuthId::Key([0xab; 32]);
    let g = AuthId::Group(Hash::digest(b"grp"));
    assert!(k < g);
    assert_ne!(k, g);

    let k_str = k.to_string();
    assert!(k_str.starts_with("key:"));
    assert_eq!(k_str.len(), 4 + 64);
    assert!(k_str.ends_with("abab"));

    let g_str = g.to_string();
    assert!(g_str.starts_with("group:"));
}

#[test]
fn auth_operation_exposes_all_operation_trait_accessors() {
    let id = Hash::digest(b"op-1");
    let dep = Hash::digest(b"dep-0");
    let author = AuthId::Key([1; 32]);
    let group_id = AuthId::Group(Hash::digest(b"grp-1"));
    let action = GroupAction::Add {
        member: GroupMember::Individual(AuthId::Key([2; 32])),
        access: Access::read(),
    };

    let op = AuthOperation {
        id,
        author,
        authorization_actor: None,
        dependencies: vec![dep],
        group_id,
        action: action.clone(),
    };

    assert_eq!(Operation::id(&op), id);
    assert_eq!(Operation::author(&op), author);
    assert_eq!(Operation::authorization_actor(&op), None);
    assert_eq!(Operation::dependencies(&op), vec![dep]);
    assert_eq!(Operation::group_id(&op), group_id);
    assert_eq!(Operation::action(&op), action);
}

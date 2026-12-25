#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_groups::groups::actions::NewGroup;
use id_groups::groups::log::{FILE_NAME, GroupLog};
use id_groups::groups::{Outcome, Pair, Role, friendship_id};
use p2panda_core::Hash;

#[test]
fn create_normal_group_sets_creator_admin_and_member_cap() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut log = GroupLog::open(&dir.path().join(FILE_NAME)).expect("open");
    let alice = [1u8; 32];

    let act = log
        .create(
            alice,
            NewGroup::Normal {
                max: Some(5),
                admins_on_create: false,
            },
        )
        .expect("create normal");
    assert_eq!(act.outcome, Outcome::Applied);
    assert_eq!(act.group, act.event);

    let view = log.view(act.group).expect("view");
    assert_eq!(view.policy.member_cap, Some(5));
    assert_eq!(view.members.get(&alice), Some(&Role::Admin));
}

#[test]
fn create_normal_rejects_admins_on_create() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut log = GroupLog::open(&dir.path().join(FILE_NAME)).expect("open");
    let err = log.create(
        [1u8; 32],
        NewGroup::Normal {
            max: None,
            admins_on_create: true,
        },
    );
    assert!(err.is_err());
    assert!(log.events().is_empty());
}

#[test]
fn create_friendship_rejects_self_and_uses_deterministic_pair_id() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut log = GroupLog::open(&dir.path().join(FILE_NAME)).expect("open");
    let alice = [4u8; 32];
    let bob = [5u8; 32];

    assert!(
        log.create(
            alice,
            NewGroup::Friendship {
                with: alice,
                admins_on_create: false,
            },
        )
        .is_err()
    );

    let act = log
        .create(
            alice,
            NewGroup::Friendship {
                with: bob,
                admins_on_create: false,
            },
        )
        .expect("create friendship");
    let pair = Pair::of(alice, bob).expect("pair");
    assert_eq!(act.group, friendship_id(&pair, 0));
    assert_eq!(act.outcome, Outcome::Applied);
}

#[test]
fn view_unknown_group_returns_error() {
    let dir = tempfile::tempdir().expect("tempdir");
    let log = GroupLog::open(&dir.path().join(FILE_NAME)).expect("open");
    assert!(log.view(Hash::from_bytes([9u8; 32])).is_err());
}

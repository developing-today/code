#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_groups::groups::actions::NewGroup;
use id_groups::groups::log::{FILE_NAME, GroupLog};
use id_groups::groups::{Body, Outcome, Role};

#[test]
fn friendship_becomes_active_only_after_other_side_joins() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut log = GroupLog::open(&dir.path().join(FILE_NAME)).expect("open");
    let alice = [10u8; 32];
    let bob = [20u8; 32];

    let created = log
        .create(
            alice,
            NewGroup::Friendship {
                with: bob,
                admins_on_create: false,
            },
        )
        .expect("create friendship");
    assert_eq!(created.outcome, Outcome::Applied);
    assert!(
        !log.view(created.group)
            .expect("view before join")
            .is_active()
    );

    let joined = log
        .record(bob, Some(created.group), Body::Join)
        .expect("bob joins");
    assert_eq!(joined.outcome, Outcome::Applied);
    let view = log.view(created.group).expect("view after join");
    assert!(view.is_active());
    assert_eq!(view.members.get(&alice), Some(&Role::Manage));
    assert_eq!(view.members.get(&bob), Some(&Role::Manage));
}

#[test]
fn friendship_with_admins_on_create_grants_admin_to_both_sides() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut log = GroupLog::open(&dir.path().join(FILE_NAME)).expect("open");
    let alice = [30u8; 32];
    let bob = [40u8; 32];

    let created = log
        .create(
            alice,
            NewGroup::Friendship {
                with: bob,
                admins_on_create: true,
            },
        )
        .expect("create admin friendship");
    log.record(bob, Some(created.group), Body::Join)
        .expect("join");

    let view = log.view(created.group).expect("view");
    assert!(view.is_active());
    assert_eq!(view.members.get(&alice), Some(&Role::Admin));
    assert_eq!(view.members.get(&bob), Some(&Role::Admin));
}

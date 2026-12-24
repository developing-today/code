#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_groups::groups::actions::NewGroup;
use id_groups::groups::log::{FILE_NAME, GroupLog};
use id_groups::groups::{Outcome, Refusal, RemoveMode, Role};

#[test]
fn admin_can_add_promote_and_remove_members() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut log = GroupLog::open(&dir.path().join(FILE_NAME)).expect("open");
    let alice = [1u8; 32];
    let bob = [2u8; 32];

    let created = log
        .create(
            alice,
            NewGroup::Normal {
                max: None,
                admins_on_create: false,
            },
        )
        .expect("create");

    let added = log.add(alice, created.group, bob, Role::Read).expect("add");
    assert_eq!(added.outcome, Outcome::Applied);
    assert_eq!(
        log.view(created.group).expect("view").members.get(&bob),
        Some(&Role::Read)
    );

    let promoted = log
        .set_role(alice, created.group, bob, Role::Write)
        .expect("set_role");
    assert_eq!(promoted.outcome, Outcome::Applied);
    assert_eq!(
        log.view(created.group).expect("view").members.get(&bob),
        Some(&Role::Write)
    );

    let removed = log
        .remove(alice, created.group, bob, RemoveMode::ServerDefault)
        .expect("remove");
    assert_eq!(removed.outcome, Outcome::Applied);
    assert!(
        !log.view(created.group)
            .expect("view")
            .members
            .contains_key(&bob)
    );
}

#[test]
fn non_admin_set_role_is_refused_and_recorded() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut log = GroupLog::open(&dir.path().join(FILE_NAME)).expect("open");
    let alice = [1u8; 32];
    let bob = [2u8; 32];

    let created = log
        .create(
            alice,
            NewGroup::Normal {
                max: None,
                admins_on_create: false,
            },
        )
        .expect("create");
    log.add(alice, created.group, bob, Role::Read).expect("add");

    let refused = log
        .set_role(bob, created.group, bob, Role::Admin)
        .expect("refused event recorded");
    assert_eq!(refused.outcome, Outcome::Refused(Refusal::NotAdmin));
    assert_eq!(log.events().len(), 3);
}

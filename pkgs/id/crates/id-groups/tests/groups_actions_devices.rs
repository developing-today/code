#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_groups::groups::actions::NewGroup;
use id_groups::groups::log::{FILE_NAME, GroupLog};
use id_groups::groups::{Outcome, Role};

#[test]
fn device_add_and_revoke_update_per_account_and_group_counts() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut log = GroupLog::open(&dir.path().join(FILE_NAME)).expect("open");
    let alice = [1u8; 32];
    let bob = [2u8; 32];
    let alice_dev1 = [11u8; 32];
    let alice_dev2 = [12u8; 32];
    let bob_dev1 = [21u8; 32];

    let created = log
        .create(
            alice,
            NewGroup::Normal {
                max: None,
                admins_on_create: false,
            },
        )
        .expect("create");
    log.add(alice, created.group, bob, Role::Write)
        .expect("add bob");

    assert_eq!(
        log.active_device_count(&created.group, &alice)
            .expect("count"),
        0
    );
    assert_eq!(
        log.group_device_count(&created.group).expect("group count"),
        0
    );

    assert_eq!(
        log.device_add(alice, created.group, alice_dev1, Role::Write)
            .expect("dev1")
            .outcome,
        Outcome::Applied
    );
    assert_eq!(
        log.device_add(alice, created.group, alice_dev2, Role::Read)
            .expect("dev2")
            .outcome,
        Outcome::Applied
    );
    assert_eq!(
        log.device_add(bob, created.group, bob_dev1, Role::Read)
            .expect("bob dev")
            .outcome,
        Outcome::Applied
    );

    assert_eq!(
        log.active_device_count(&created.group, &alice)
            .expect("alice count"),
        2
    );
    assert_eq!(
        log.active_device_count(&created.group, &bob)
            .expect("bob count"),
        1
    );
    assert_eq!(log.group_device_count(&created.group).expect("total"), 3);

    assert_eq!(
        log.device_revoke(alice, created.group, alice_dev1)
            .expect("revoke dev1")
            .outcome,
        Outcome::Applied
    );
    assert_eq!(
        log.active_device_count(&created.group, &alice)
            .expect("alice after"),
        1
    );
    assert_eq!(
        log.group_device_count(&created.group).expect("total after"),
        2
    );
}

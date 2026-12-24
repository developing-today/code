#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_groups::groups::actions::NewGroup;
use id_groups::groups::log::{FILE_NAME, GroupLog};
use id_groups::groups::{Body, OnMemberRemoved, Outcome, Policy, Refusal, RemoveMode, Role};
use p2panda_core::Hash;

#[test]
fn last_member_leaving_dissolves_group_and_blocks_further_adds() {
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
    // Current design is policy-driven: a normal group's default policy is
    // OnMemberRemoved::Continue ("removal continues the group",
    // id_events::groups::policy::Policy::default). Dissolve-on-removal is
    // a policy choice, so set it before the last member leaves.
    let policy = log.view(created.group).expect("view").policy;
    log.record(
        alice,
        Some(created.group),
        Body::Policy(Policy {
            on_member_removed: OnMemberRemoved::Dissolve,
            ..policy
        }),
    )
    .expect("set dissolve policy");
    let left = log
        .remove(alice, created.group, alice, RemoveMode::Revoke)
        .expect("self leave");
    assert_eq!(left.outcome, Outcome::Applied);

    let view = log.view(created.group).expect("view dissolved");
    assert!(view.dissolved_by.is_some());
    assert!(!view.is_active());

    let after = log
        .add(alice, created.group, bob, Role::Read)
        .expect("recorded");
    assert_eq!(after.outcome, Outcome::Refused(Refusal::Dissolved));
}

#[test]
fn actions_on_unknown_group_fail_before_recording() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut log = GroupLog::open(&dir.path().join(FILE_NAME)).expect("open");
    let missing = Hash::from_bytes([77u8; 32]);
    let alice = [1u8; 32];
    let bob = [2u8; 32];

    assert!(log.add(alice, missing, bob, Role::Read).is_err());
    assert!(log.set_role(alice, missing, bob, Role::Write).is_err());
    assert!(log.remove(alice, missing, bob, RemoveMode::Revoke).is_err());
    assert!(log.device_add(alice, missing, bob, Role::Read).is_err());
    assert!(log.events().is_empty());
}

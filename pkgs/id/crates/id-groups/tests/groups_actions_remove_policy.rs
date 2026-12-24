#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_groups::groups::actions::NewGroup;
use id_groups::groups::log::{FILE_NAME, GroupLog};
use id_groups::groups::{Body, Outcome, Policy, RemoveMode, RemoveModeKind, RemovePolicy, Role};

#[test]
fn remove_rejects_mode_disallowed_by_group_policy_without_recording() {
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

    let mut policy = Policy::default();
    policy.remove_policy = RemovePolicy {
        allowed_modes: vec![RemoveModeKind::Revoke],
        allowed_successors: Vec::new(),
        default_mode: RemoveMode::Revoke,
    };
    let pol_rec = log
        .record(alice, Some(created.group), Body::Policy(policy))
        .expect("policy update");
    assert_eq!(pol_rec.outcome, Outcome::Applied);
    let count_before = log.events().len();

    assert!(
        log.remove(alice, created.group, bob, RemoveMode::KeepPrior)
            .is_err()
    );
    assert_eq!(log.events().len(), count_before);

    let ok = log
        .remove(alice, created.group, bob, RemoveMode::ServerDefault)
        .expect("server default resolves to Revoke");
    assert_eq!(ok.outcome, Outcome::Applied);
    assert_eq!(log.events().len(), count_before + 1);
}

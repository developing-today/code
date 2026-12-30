#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_groups::groups::actions::NewGroup;
use id_groups::groups::log::{FILE_NAME, GroupLog};
use id_groups::groups::{Delegate, Delegation, Outcome, Role};

#[test]
fn set_delegation_and_delegate_with_mode_change_and_revoke() {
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

    let delegated = log
        .delegate(
            alice,
            created.group,
            Delegate {
                grantee: bob,
                scope: Role::Write,
                can_redelegate: false,
                expires_at: None,
            },
            Some(Delegation::KeepPrior),
        )
        .expect("delegate with mode change");
    assert!(delegated.mode_change.is_some());
    let grant = delegated.grant.expect("grant action");
    assert_eq!(grant.outcome, Outcome::Applied);
    assert_eq!(
        log.view(created.group).expect("view").policy.delegation,
        Some(Delegation::KeepPrior)
    );

    let revoked = log
        .revoke(alice, created.group, grant.event)
        .expect("revoke");
    assert_eq!(revoked.outcome, Outcome::Applied);
}

#[test]
fn delegate_rolls_back_mode_change_atomically_when_grant_is_refused() {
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
    let events_before = log.events().len();

    let delegated = log
        .delegate(
            alice,
            created.group,
            Delegate {
                grantee: bob,
                scope: Role::Admin,
                can_redelegate: false,
                expires_at: None,
            },
            Some(Delegation::KeepPrior),
        )
        .expect("atomic pair evaluated");
    assert!(delegated.mode_change.is_none());
    let grant = delegated.grant.expect("refused grant reported");
    assert!(matches!(grant.outcome, Outcome::Refused(_)));
    assert_eq!(log.events().len(), events_before);
    assert_eq!(
        log.view(created.group).expect("view").policy.delegation,
        None
    );
}

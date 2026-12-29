//! Integration tests for `id_grants::Grant::validate` (`#5799`, `#5802`, `#14790`).
//!
//! Verifies creation-time invariants across identity, public, snapshot-once,
//! and delegable grants.

use std::collections::BTreeSet;

use id_grants::{Delegation, Duration, Grant, GrantError, GrantId, Operation, Scope, Subject};

fn base_grant() -> Grant {
    Grant {
        id: GrantId(String::from("grant-1")),
        issuer: String::from("owner-key"),
        subject: Subject::Identity(String::from("reader-key")),
        scopes: BTreeSet::from([Scope::Object(String::from("obj-1"))]),
        operations: BTreeSet::from([Operation::Read]),
        duration: Duration::Standing,
        delegation: Delegation::default(),
        parent: None,
    }
}

#[test]
fn operation_wire_names_and_valid_grant_succeed() {
    assert_eq!(Operation::Read.name(), "read");
    assert_eq!(Operation::Subscribe.name(), "subscribe");
    assert_eq!(Operation::Write.name(), "write");
    assert_eq!(Operation::Append.name(), "append");

    assert_eq!(base_grant().validate(), Ok(()));

    let mut public_read = base_grant();
    public_read.subject = Subject::Public;
    public_read.operations = BTreeSet::from([Operation::Read, Operation::Subscribe]);
    assert_eq!(public_read.validate(), Ok(()));
}

#[test]
fn grant_validate_rejects_empty_and_inconsistent_fields() {
    let mut empty_id = base_grant();
    empty_id.id = GrantId(String::new());
    assert_eq!(empty_id.validate(), Err(GrantError::EmptyName));

    let mut empty_scopes = base_grant();
    empty_scopes.scopes.clear();
    assert_eq!(empty_scopes.validate(), Err(GrantError::EmptyScope));

    let mut empty_ops = base_grant();
    empty_ops.operations.clear();
    assert_eq!(empty_ops.validate(), Err(GrantError::EmptyOperations));

    let mut sub_only = base_grant();
    sub_only.operations = BTreeSet::from([Operation::Subscribe]);
    assert_eq!(sub_only.validate(), Err(GrantError::SubscribeWithoutRead));

    let mut bad_redelegate = base_grant();
    bad_redelegate.delegation = Delegation {
        may_delegate: false,
        may_redelegate: true,
    };
    assert_eq!(
        bad_redelegate.validate(),
        Err(GrantError::RedelegateWithoutDelegate)
    );
}

#[test]
fn grant_validate_enforces_public_and_snapshot_once_restrictions() {
    let mut public_write = base_grant();
    public_write.subject = Subject::Public;
    public_write.operations.insert(Operation::Write);
    assert_eq!(
        public_write.validate(),
        Err(GrantError::PublicOperation(Operation::Write))
    );

    let mut public_delegate = base_grant();
    public_delegate.subject = Subject::Public;
    public_delegate.delegation.may_delegate = true;
    assert_eq!(
        public_delegate.validate(),
        Err(GrantError::PublicDelegation)
    );

    let mut snap_sub = base_grant();
    snap_sub.duration = Duration::SnapshotOnce;
    snap_sub.operations.insert(Operation::Subscribe);
    assert_eq!(
        snap_sub.validate(),
        Err(GrantError::SnapshotOnceNotReadOnly)
    );

    let mut snap_delegate = base_grant();
    snap_delegate.duration = Duration::SnapshotOnce;
    snap_delegate.delegation.may_delegate = true;
    assert_eq!(
        snap_delegate.validate(),
        Err(GrantError::SnapshotOnceNotReadOnly)
    );
}

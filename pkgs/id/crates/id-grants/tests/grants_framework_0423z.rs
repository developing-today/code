//! Selective-sharing grant lifecycle, expiry, snapshot-once, and revocation tests
//! for `id-grants`.

use std::collections::BTreeSet;

use id_grants::{
    AccessRequest, Decision, Delegation, Duration, Grant, GrantId, GrantSet, Operation, Requester,
    Scope, Subject,
};

fn ops(list: &[Operation]) -> BTreeSet<Operation> {
    list.iter().copied().collect()
}

fn scopes(list: &[Scope]) -> BTreeSet<Scope> {
    list.iter().cloned().collect()
}

#[test]
fn public_grant_permits_anonymous_read_and_refuses_write_or_delegation()
-> Result<(), Box<dyn std::error::Error>> {
    let mut set = GrantSet::new();
    let pub_read = Grant {
        id: GrantId("g-pub-read".to_owned()),
        issuer: "owner-1".to_owned(),
        subject: Subject::Public,
        scopes: scopes(&[Scope::Object("doc-1".to_owned())]),
        operations: ops(&[Operation::Read]),
        duration: Duration::Standing,
        delegation: Delegation::default(),
        parent: None,
    };
    set.insert_root(pub_read)?;

    let anon_read = AccessRequest {
        requester: None,
        object: "doc-1",
        collection: None,
        operation: Operation::Read,
        now: 1_700_000_000,
    };
    assert_eq!(
        set.authorize(&anon_read),
        Decision::Allow(GrantId("g-pub-read".to_owned()))
    );

    // Existence privacy: missing object and ungranted operation both return Decision::Deny.
    let missing_obj = AccessRequest {
        object: "doc-unknown",
        ..anon_read
    };
    assert_eq!(set.authorize(&missing_obj), Decision::Deny);
    let write_req = AccessRequest {
        operation: Operation::Write,
        ..anon_read
    };
    assert_eq!(set.authorize(&write_req), Decision::Deny);

    // Public grants cannot carry Write or delegation.
    let bad_public_write = Grant {
        id: GrantId("g-pub-write".to_owned()),
        issuer: "owner-1".to_owned(),
        subject: Subject::Public,
        scopes: scopes(&[Scope::Object("doc-1".to_owned())]),
        operations: ops(&[Operation::Read, Operation::Write]),
        duration: Duration::Standing,
        delegation: Delegation::default(),
        parent: None,
    };
    assert!(set.insert_root(bad_public_write).is_err());

    let bad_public_delegate = Grant {
        id: GrantId("g-pub-del".to_owned()),
        issuer: "owner-1".to_owned(),
        subject: Subject::Public,
        scopes: scopes(&[Scope::Object("doc-1".to_owned())]),
        operations: ops(&[Operation::Read]),
        duration: Duration::Standing,
        delegation: Delegation {
            may_delegate: true,
            may_redelegate: false,
        },
        parent: None,
    };
    assert!(set.insert_root(bad_public_delegate).is_err());
    Ok(())
}

#[test]
fn expiry_snapshot_once_and_revocation_enforce_boundaries()
-> Result<(), Box<dyn std::error::Error>> {
    let mut set = GrantSet::new();
    let alice = Requester {
        identity: "alice".to_owned(),
        groups: BTreeSet::new(),
    };

    let expiring = Grant {
        id: GrantId("g-exp".to_owned()),
        issuer: "owner-1".to_owned(),
        subject: Subject::Identity("alice".to_owned()),
        scopes: scopes(&[Scope::Collection("col-a".to_owned())]),
        operations: ops(&[Operation::Read]),
        duration: Duration::ExpiresAt(1_000),
        delegation: Delegation::default(),
        parent: None,
    };
    set.insert_root(expiring)?;

    // Inclusive at exact expiry timestamp, denied strictly after.
    let at_boundary = AccessRequest {
        requester: Some(&alice),
        object: "obj-42",
        collection: Some("col-a"),
        operation: Operation::Read,
        now: 1_000,
    };
    assert_eq!(
        set.authorize(&at_boundary),
        Decision::Allow(GrantId("g-exp".to_owned()))
    );
    let after_boundary = AccessRequest {
        now: 1_001,
        ..at_boundary
    };
    assert_eq!(set.authorize(&after_boundary), Decision::Deny);

    // SnapshotOnce allows one read, then denies after consume_snapshot.
    let snap_id = GrantId("g-snap".to_owned());
    let snap = Grant {
        id: snap_id.clone(),
        issuer: "owner-1".to_owned(),
        subject: Subject::Identity("alice".to_owned()),
        scopes: scopes(&[Scope::Object("doc-snap".to_owned())]),
        operations: ops(&[Operation::Read]),
        duration: Duration::SnapshotOnce,
        delegation: Delegation::default(),
        parent: None,
    };
    set.insert_root(snap)?;

    let snap_req = AccessRequest {
        requester: Some(&alice),
        object: "doc-snap",
        collection: None,
        operation: Operation::Read,
        now: 500,
    };
    assert_eq!(set.authorize(&snap_req), Decision::Allow(snap_id.clone()));
    assert!(set.consume_snapshot(&snap_id));
    assert_eq!(set.consumed_count(), 1);
    assert_eq!(set.authorize(&snap_req), Decision::Deny);

    // Revocation updates count and immediately denies live grants.
    assert!(set.revoke(&GrantId("g-exp".to_owned())));
    assert_eq!(set.revoked_count(), 1);
    assert_eq!(set.authorize(&at_boundary), Decision::Deny);
    Ok(())
}

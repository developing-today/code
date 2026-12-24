#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_grants::{
    AccessRequest, Decision, Delegation, Duration, Grant, GrantError, GrantId, GrantSet, Operation,
    Requester, Scope, Subject,
};

fn requester(id: &str) -> Requester {
    Requester {
        identity: id.to_owned(),
        groups: BTreeSet::new(),
    }
}

#[test]
fn delegation_attenuation_and_cascading_revocation() {
    let mut set = GrantSet::new();
    let root = Grant {
        id: GrantId("root-1".to_owned()),
        issuer: "owner".to_owned(),
        subject: Subject::Identity("alice".to_owned()),
        scopes: BTreeSet::from([
            Scope::Object("doc-1".to_owned()),
            Scope::Object("doc-2".to_owned()),
        ]),
        operations: BTreeSet::from([Operation::Read, Operation::Subscribe]),
        duration: Duration::ExpiresAt(2_000),
        delegation: Delegation {
            may_delegate: true,
            may_redelegate: false,
        },
        parent: None,
    };
    set.insert_root(root).unwrap();

    let child = Grant {
        id: GrantId("child-1".to_owned()),
        issuer: "alice".to_owned(),
        subject: Subject::Identity("bob".to_owned()),
        scopes: BTreeSet::from([Scope::Object("doc-1".to_owned())]),
        operations: BTreeSet::from([Operation::Read]),
        duration: Duration::ExpiresAt(1_500),
        delegation: Delegation::default(),
        parent: Some(GrantId("root-1".to_owned())),
    };
    set.insert_delegated(child, &requester("alice"), 1_000)
        .unwrap();

    let bob = requester("bob");
    let req = AccessRequest {
        requester: Some(&bob),
        object: "doc-1",
        collection: None,
        operation: Operation::Read,
        now: 1_200,
    };
    assert_eq!(
        set.authorize(&req),
        Decision::Allow(GrantId("child-1".to_owned()))
    );

    // Revoking root cascades immediately to child.
    assert!(set.revoke(&GrantId("root-1".to_owned())));
    assert_eq!(set.authorize(&req), Decision::Deny);
    assert!(!set.is_live(&GrantId("child-1".to_owned()), 1_200));
}

#[test]
fn snapshot_once_allows_single_read_until_consumed() {
    let mut set = GrantSet::new();
    let snap = Grant {
        id: GrantId("snap-1".to_owned()),
        issuer: "owner".to_owned(),
        subject: Subject::Identity("carol".to_owned()),
        scopes: BTreeSet::from([Scope::Object("doc-9".to_owned())]),
        operations: BTreeSet::from([Operation::Read]),
        duration: Duration::SnapshotOnce,
        delegation: Delegation::default(),
        parent: None,
    };
    set.insert_root(snap).unwrap();

    let carol = requester("carol");
    let req = AccessRequest {
        requester: Some(&carol),
        object: "doc-9",
        collection: None,
        operation: Operation::Read,
        now: 500,
    };
    assert_eq!(
        set.authorize(&req),
        Decision::Allow(GrantId("snap-1".to_owned()))
    );
    assert!(set.consume_snapshot(&GrantId("snap-1".to_owned())));
    assert_eq!(set.authorize(&req), Decision::Deny);
}

#[test]
fn public_grant_refuses_write_and_delegation_at_validation() {
    let bad_write = Grant {
        id: GrantId("pub-w".to_owned()),
        issuer: "owner".to_owned(),
        subject: Subject::Public,
        scopes: BTreeSet::from([Scope::Object("doc-1".to_owned())]),
        operations: BTreeSet::from([Operation::Read, Operation::Write]),
        duration: Duration::Standing,
        delegation: Delegation::default(),
        parent: None,
    };
    assert!(matches!(
        bad_write.validate(),
        Err(GrantError::PublicOperation(_))
    ));

    let bad_del = Grant {
        id: GrantId("pub-d".to_owned()),
        issuer: "owner".to_owned(),
        subject: Subject::Public,
        scopes: BTreeSet::from([Scope::Object("doc-1".to_owned())]),
        operations: BTreeSet::from([Operation::Read]),
        duration: Duration::Standing,
        delegation: Delegation {
            may_delegate: true,
            may_redelegate: false,
        },
        parent: None,
    };
    assert!(matches!(
        bad_del.validate(),
        Err(GrantError::PublicDelegation)
    ));
}

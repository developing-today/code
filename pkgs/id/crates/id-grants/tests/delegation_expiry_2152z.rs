//! Additive validation, delegation attenuation, expiry, and revocation tests for `id-grants` (Refs #14790).

use std::collections::BTreeSet;

use id_grants::{
    AccessRequest, Decision, Delegation, Duration, Grant, GrantError, GrantId, GrantSet, Operation,
    Requester, Scope, Subject,
};

fn base_root_grant(
    id: &str,
    subject: Subject,
    duration: Duration,
    delegation: Delegation,
) -> Grant {
    Grant {
        id: GrantId(id.to_owned()),
        issuer: "owner".to_owned(),
        subject,
        scopes: BTreeSet::from([
            Scope::Object("obj-1".to_owned()),
            Scope::Object("obj-2".to_owned()),
        ]),
        operations: BTreeSet::from([Operation::Read, Operation::Subscribe]),
        duration,
        delegation,
        parent: None,
    }
}

#[test]
fn grant_validate_enforces_structural_and_public_safety_invariants() {
    let mut bad_sub = base_root_grant(
        "g-sub",
        Subject::Identity("alice".to_owned()),
        Duration::Standing,
        Delegation::default(),
    );
    bad_sub.operations = BTreeSet::from([Operation::Subscribe]);
    assert_eq!(bad_sub.validate(), Err(GrantError::SubscribeWithoutRead));

    let mut bad_snap = base_root_grant(
        "g-snap",
        Subject::Identity("alice".to_owned()),
        Duration::SnapshotOnce,
        Delegation::default(),
    );
    bad_snap.operations = BTreeSet::from([Operation::Read, Operation::Write]);
    assert_eq!(
        bad_snap.validate(),
        Err(GrantError::SnapshotOnceNotReadOnly)
    );

    let mut bad_pub_write = base_root_grant(
        "g-pub-w",
        Subject::Public,
        Duration::Standing,
        Delegation::default(),
    );
    bad_pub_write.operations = BTreeSet::from([Operation::Read, Operation::Write]);
    assert_eq!(
        bad_pub_write.validate(),
        Err(GrantError::PublicOperation(Operation::Write))
    );

    let bad_pub_delegate = base_root_grant(
        "g-pub-del",
        Subject::Public,
        Duration::Standing,
        Delegation {
            may_delegate: true,
            may_redelegate: false,
        },
    );
    assert_eq!(
        bad_pub_delegate.validate(),
        Err(GrantError::PublicDelegation)
    );

    let bad_redelegate = base_root_grant(
        "g-redel",
        Subject::Identity("alice".to_owned()),
        Duration::Standing,
        Delegation {
            may_delegate: false,
            may_redelegate: true,
        },
    );
    assert_eq!(
        bad_redelegate.validate(),
        Err(GrantError::RedelegateWithoutDelegate)
    );
}

#[test]
fn delegation_attenuation_expiry_boundaries_and_revocation_cascade() {
    let mut set = GrantSet::new();
    let root = base_root_grant(
        "root-alice",
        Subject::Identity("alice".to_owned()),
        Duration::ExpiresAt(1_000),
        Delegation {
            may_delegate: true,
            may_redelegate: false,
        },
    );
    assert_eq!(set.insert_root(root.clone()), Ok(()));
    assert_eq!(set.insert_root(root), Err(GrantError::DuplicateId));

    let alice = Requester {
        identity: "alice".to_owned(),
        groups: BTreeSet::new(),
    };
    let bob = Requester {
        identity: "bob".to_owned(),
        groups: BTreeSet::new(),
    };

    // Child widening scope beyond parent must be rejected.
    let wider_child = Grant {
        id: GrantId("child-wide".to_owned()),
        issuer: "alice".to_owned(),
        subject: Subject::Identity("bob".to_owned()),
        scopes: BTreeSet::from([Scope::Object("obj-999".to_owned())]),
        operations: BTreeSet::from([Operation::Read]),
        duration: Duration::ExpiresAt(900),
        delegation: Delegation::default(),
        parent: Some(GrantId("root-alice".to_owned())),
    };
    assert_eq!(
        set.insert_delegated(wider_child, &alice, 500),
        Err(GrantError::WiderScope)
    );

    // Valid attenuated child grant for Bob through t=900 (inclusive).
    let child = Grant {
        id: GrantId("child-bob".to_owned()),
        issuer: "alice".to_owned(),
        subject: Subject::Identity("bob".to_owned()),
        scopes: BTreeSet::from([Scope::Object("obj-1".to_owned())]),
        operations: BTreeSet::from([Operation::Read]),
        duration: Duration::ExpiresAt(900),
        delegation: Delegation::default(),
        parent: Some(GrantId("root-alice".to_owned())),
    };
    assert_eq!(set.insert_delegated(child, &alice, 500), Ok(()));

    let req_at_900 = AccessRequest {
        requester: Some(&bob),
        object: "obj-1",
        collection: None,
        operation: Operation::Read,
        now: 900,
    };
    assert_eq!(
        set.authorize(&req_at_900),
        Decision::Allow(GrantId("child-bob".to_owned()))
    );
    assert_eq!(
        set.authorize_rooted_in(&req_at_900, "owner"),
        Decision::Allow(GrantId("child-bob".to_owned()))
    );
    assert_eq!(
        set.authorize_rooted_in(&req_at_900, "other-owner"),
        Decision::Deny
    );

    let req_at_901 = AccessRequest {
        now: 901,
        ..req_at_900
    };
    assert_eq!(set.authorize(&req_at_901), Decision::Deny);

    // Revoking root immediately invalidates the delegated child.
    assert!(set.revoke(&GrantId("root-alice".to_owned())));
    assert_eq!(set.revoked_count(), 1);
    assert_eq!(set.authorize(&req_at_900), Decision::Deny);
    assert!(!set.is_live(&GrantId("child-bob".to_owned()), 500));
}

#[test]
fn snapshot_once_grant_authorizes_until_consumed_and_then_denies() {
    let mut set = GrantSet::new();
    let snap = Grant {
        id: GrantId("snap-1".to_owned()),
        issuer: "owner".to_owned(),
        subject: Subject::Public,
        scopes: BTreeSet::from([Scope::Collection("col-docs".to_owned())]),
        operations: BTreeSet::from([Operation::Read]),
        duration: Duration::SnapshotOnce,
        delegation: Delegation::default(),
        parent: None,
    };
    assert_eq!(set.insert_root(snap), Ok(()));

    let req = AccessRequest {
        requester: None,
        object: "doc-42",
        collection: Some("col-docs"),
        operation: Operation::Read,
        now: 100,
    };
    assert_eq!(
        set.authorize(&req),
        Decision::Allow(GrantId("snap-1".to_owned()))
    );
    assert!(set.consume_snapshot(&GrantId("snap-1".to_owned())));
    assert_eq!(set.consumed_count(), 1);
    assert_eq!(set.authorize(&req), Decision::Deny);
}

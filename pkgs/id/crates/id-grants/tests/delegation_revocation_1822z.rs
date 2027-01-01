//! Contract tests for `id-grants` creation validation, delegation attenuation,
//! cascading revocation, expiry boundaries, and snapshot-once lifecycle
//! (Refs #5799, #14790, #5802).

use std::collections::BTreeSet;

use id_grants::{
    AccessRequest, Decision, Delegation, Duration, Grant, GrantError, GrantId, GrantSet,
    MAX_DELEGATION_DEPTH, Operation, Requester, Scope, Subject, check_attenuation,
};

fn requester(identity: &str, groups: &[&str]) -> Requester {
    Requester {
        identity: identity.to_owned(),
        groups: groups.iter().map(|g| (*g).to_owned()).collect(),
    }
}

fn base_root_grant(
    id: &str,
    subject: Subject,
    duration: Duration,
    delegation: Delegation,
) -> Grant {
    Grant {
        id: GrantId(id.to_owned()),
        issuer: "owner-alice".to_owned(),
        subject,
        scopes: BTreeSet::from([
            Scope::Object("doc-1".to_owned()),
            Scope::Collection("col-a".to_owned()),
        ]),
        operations: BTreeSet::from([Operation::Read, Operation::Subscribe, Operation::Write]),
        duration,
        delegation,
        parent: None,
    }
}

#[test]
fn grant_validate_enforces_creation_invariants() {
    let valid_delegation = Delegation {
        may_delegate: false,
        may_redelegate: false,
    };

    // Empty grant id / issuer / subject / scope id -> EmptyName.
    let mut empty_id = base_root_grant(
        "",
        Subject::Identity("bob".to_owned()),
        Duration::Standing,
        valid_delegation,
    );
    assert_eq!(empty_id.validate(), Err(GrantError::EmptyName));
    empty_id.id = GrantId("g-ok".to_owned());
    empty_id.issuer = String::new();
    assert_eq!(empty_id.validate(), Err(GrantError::EmptyName));

    // Empty scopes & empty operations.
    let mut empty_scopes = base_root_grant(
        "g-empty-scope",
        Subject::Identity("bob".to_owned()),
        Duration::Standing,
        valid_delegation,
    );
    empty_scopes.scopes.clear();
    assert_eq!(empty_scopes.validate(), Err(GrantError::EmptyScope));

    let mut empty_ops = base_root_grant(
        "g-empty-ops",
        Subject::Identity("bob".to_owned()),
        Duration::Standing,
        valid_delegation,
    );
    empty_ops.operations.clear();
    assert_eq!(empty_ops.validate(), Err(GrantError::EmptyOperations));

    // Subscribe requires Read.
    let mut sub_no_read = base_root_grant(
        "g-sub",
        Subject::Identity("bob".to_owned()),
        Duration::Standing,
        valid_delegation,
    );
    sub_no_read.operations = BTreeSet::from([Operation::Subscribe]);
    assert_eq!(
        sub_no_read.validate(),
        Err(GrantError::SubscribeWithoutRead)
    );

    // may_redelegate requires may_delegate.
    let bad_delegation = base_root_grant(
        "g-redeg",
        Subject::Identity("bob".to_owned()),
        Duration::Standing,
        Delegation {
            may_delegate: false,
            may_redelegate: true,
        },
    );
    assert_eq!(
        bad_delegation.validate(),
        Err(GrantError::RedelegateWithoutDelegate)
    );

    // Public grant rejects Write / Append and delegation.
    let mut public_write = base_root_grant(
        "g-pub-w",
        Subject::Public,
        Duration::Standing,
        valid_delegation,
    );
    public_write.operations = BTreeSet::from([Operation::Read, Operation::Append]);
    assert_eq!(
        public_write.validate(),
        Err(GrantError::PublicOperation(Operation::Append))
    );

    let mut public_del = base_root_grant(
        "g-pub-del",
        Subject::Public,
        Duration::Standing,
        Delegation {
            may_delegate: true,
            may_redelegate: false,
        },
    );
    public_del.operations = BTreeSet::from([Operation::Read]);
    assert_eq!(public_del.validate(), Err(GrantError::PublicDelegation));

    // SnapshotOnce must be Read-only and non-delegable.
    let mut snap_write = base_root_grant(
        "g-snap-w",
        Subject::Identity("bob".to_owned()),
        Duration::SnapshotOnce,
        valid_delegation,
    );
    snap_write.operations = BTreeSet::from([Operation::Read, Operation::Subscribe]);
    assert_eq!(
        snap_write.validate(),
        Err(GrantError::SnapshotOnceNotReadOnly)
    );
}

#[test]
fn check_attenuation_rejects_privilege_escalation_and_later_expiry() {
    let bob = requester("bob", &["eng"]);
    let carol = requester("carol", &[]);

    let parent = base_root_grant(
        "g-parent",
        Subject::Identity("bob".to_owned()),
        Duration::ExpiresAt(500),
        Delegation {
            may_delegate: true,
            may_redelegate: false,
        },
    );

    let make_child = || Grant {
        id: GrantId("g-child".to_owned()),
        issuer: "bob".to_owned(),
        subject: Subject::Identity("carol".to_owned()),
        scopes: BTreeSet::from([Scope::Object("doc-1".to_owned())]),
        operations: BTreeSet::from([Operation::Read]),
        duration: Duration::ExpiresAt(400),
        delegation: Delegation::default(),
        parent: Some(GrantId("g-parent".to_owned())),
    };

    assert_eq!(check_attenuation(&parent, &make_child(), &bob), Ok(()));

    // Parent not delegable.
    let mut non_del_parent = parent.clone();
    non_del_parent.delegation.may_delegate = false;
    assert_eq!(
        check_attenuation(&non_del_parent, &make_child(), &bob),
        Err(GrantError::ParentNotDelegable)
    );

    // Delegator not covered by parent subject.
    assert_eq!(
        check_attenuation(&parent, &make_child(), &carol),
        Err(GrantError::DelegatorNotSubject)
    );

    // Child issuer != delegator identity.
    let mut wrong_issuer = make_child();
    wrong_issuer.issuer = "mallory".to_owned();
    assert_eq!(
        check_attenuation(&parent, &wrong_issuer, &bob),
        Err(GrantError::IssuerNotDelegator)
    );

    // Wider scope.
    let mut wider = make_child();
    wider.scopes.insert(Scope::Object("doc-999".to_owned()));
    assert_eq!(
        check_attenuation(&parent, &wider, &bob),
        Err(GrantError::WiderScope)
    );

    // Extra operation.
    let mut extra_op = make_child();
    extra_op.operations.insert(Operation::Append);
    assert_eq!(
        check_attenuation(&parent, &extra_op, &bob),
        Err(GrantError::ExtraOperation(Operation::Append))
    );

    // Later expiry & standing under expiring parent.
    let mut later = make_child();
    later.duration = Duration::ExpiresAt(501);
    assert_eq!(
        check_attenuation(&parent, &later, &bob),
        Err(GrantError::LaterExpiry)
    );
    let mut standing = make_child();
    standing.duration = Duration::Standing;
    assert_eq!(
        check_attenuation(&parent, &standing, &bob),
        Err(GrantError::LaterExpiry)
    );

    // Re-delegation when parent disallows may_redelegate.
    let mut redeg = make_child();
    redeg.delegation.may_delegate = true;
    assert_eq!(
        check_attenuation(&parent, &redeg, &bob),
        Err(GrantError::RedelegationNotAllowed)
    );
}

#[test]
fn multihop_delegation_cascading_revocation_and_root_issuer_checks() -> Result<(), String> {
    let mut set = GrantSet::new();
    let bob = requester("bob", &["ops"]);
    let carol = requester("carol", &[]);
    let dave = requester("dave", &[]);

    let root = base_root_grant(
        "g-01-root",
        Subject::Identity("bob".to_owned()),
        Duration::ExpiresAt(1000),
        Delegation {
            may_delegate: true,
            may_redelegate: true,
        },
    );
    set.insert_root(root)
        .map_err(|e| format!("insert_root failed: {e}"))?;

    let mid = Grant {
        id: GrantId("g-02-mid".to_owned()),
        issuer: "bob".to_owned(),
        subject: Subject::Identity("carol".to_owned()),
        scopes: BTreeSet::from([Scope::Collection("col-a".to_owned())]),
        operations: BTreeSet::from([Operation::Read, Operation::Subscribe]),
        duration: Duration::ExpiresAt(800),
        delegation: Delegation {
            may_delegate: true,
            may_redelegate: false,
        },
        parent: Some(GrantId("g-01-root".to_owned())),
    };
    set.insert_delegated(mid, &bob, 100)
        .map_err(|e| format!("insert_delegated mid failed: {e}"))?;

    let leaf = Grant {
        id: GrantId("g-03-leaf".to_owned()),
        issuer: "carol".to_owned(),
        subject: Subject::Identity("dave".to_owned()),
        scopes: BTreeSet::from([Scope::Collection("col-a".to_owned())]),
        operations: BTreeSet::from([Operation::Read]),
        duration: Duration::ExpiresAt(600),
        delegation: Delegation::default(),
        parent: Some(GrantId("g-02-mid".to_owned())),
    };
    set.insert_delegated(leaf, &carol, 100)
        .map_err(|e| format!("insert_delegated leaf failed: {e}"))?;

    assert_eq!(set.len(), 3);
    assert_eq!(set.live_count(600), 3);
    assert!(set.is_live(&GrantId("g-03-leaf".to_owned()), 600));
    assert!(!set.is_live(&GrantId("g-03-leaf".to_owned()), 601));

    let req_at_600 = AccessRequest {
        requester: Some(&dave),
        object: "any-doc-in-col",
        collection: Some("col-a"),
        operation: Operation::Read,
        now: 600,
    };
    assert_eq!(
        set.authorize(&req_at_600),
        Decision::Allow(GrantId("g-03-leaf".to_owned()))
    );
    assert_eq!(
        set.authorize_rooted_in(&req_at_600, "owner-alice"),
        Decision::Allow(GrantId("g-03-leaf".to_owned()))
    );
    assert_eq!(
        set.authorize_rooted_in(&req_at_600, "spoofed-owner"),
        Decision::Deny
    );

    // Revoking mid-chain grant immediately invalidates both mid and leaf.
    assert!(set.revoke(&GrantId("g-02-mid".to_owned())));
    assert!(!set.revoke(&GrantId("g-nonexistent".to_owned())));
    assert_eq!(set.revoked_count(), 1);
    assert!(!set.is_live(&GrantId("g-02-mid".to_owned()), 200));
    assert!(!set.is_live(&GrantId("g-03-leaf".to_owned()), 200));
    assert_eq!(set.live_count(200), 1);
    assert_eq!(set.authorize(&req_at_600), Decision::Deny);
    Ok(())
}

#[test]
fn group_collection_snapshot_once_and_requester_serde_roundtrip() -> Result<(), String> {
    assert_eq!(MAX_DELEGATION_DEPTH, 64);

    let mut set = GrantSet::new();
    let member = requester("erin", &["team-core"]);
    let outsider = requester("frank", &["team-other"]);

    let snap_grant = Grant {
        id: GrantId("g-snap-01".to_owned()),
        issuer: "owner-alice".to_owned(),
        subject: Subject::Group("team-core".to_owned()),
        scopes: BTreeSet::from([Scope::Collection("col-docs".to_owned())]),
        operations: BTreeSet::from([Operation::Read]),
        duration: Duration::SnapshotOnce,
        delegation: Delegation::default(),
        parent: None,
    };
    set.insert_root(snap_grant)
        .map_err(|e| format!("insert snap grant failed: {e}"))?;

    let req_member = AccessRequest {
        requester: Some(&member),
        object: "obj-42",
        collection: Some("col-docs"),
        operation: Operation::Read,
        now: 100,
    };
    let req_outsider = AccessRequest {
        requester: Some(&outsider),
        object: "obj-42",
        collection: Some("col-docs"),
        operation: Operation::Read,
        now: 100,
    };
    assert_eq!(
        set.authorize(&req_member),
        Decision::Allow(GrantId("g-snap-01".to_owned()))
    );
    assert_eq!(set.authorize(&req_outsider), Decision::Deny);

    assert!(set.consume_snapshot(&GrantId("g-snap-01".to_owned())));
    assert_eq!(set.consumed_count(), 1);
    assert_eq!(set.authorize(&req_member), Decision::Deny);

    let json =
        serde_json::to_string(&member).map_err(|e| format!("requester serialize failed: {e}"))?;
    let roundtrip: Requester =
        serde_json::from_str(&json).map_err(|e| format!("requester deserialize failed: {e}"))?;
    assert_eq!(roundtrip, member);
    Ok(())
}

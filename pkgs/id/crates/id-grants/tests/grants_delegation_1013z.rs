#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_grants::{
    AccessRequest, Decision, Delegation, Duration, Grant, GrantError, GrantId, GrantSet, Operation,
    Requester, Scope, Subject,
};

fn requester(identity: &str) -> Requester {
    Requester {
        identity: identity.to_owned(),
        groups: BTreeSet::new(),
    }
}

fn delegable_root() -> Grant {
    Grant {
        id: GrantId("root-1".to_owned()),
        issuer: "owner".to_owned(),
        subject: Subject::Identity("alice".to_owned()),
        scopes: BTreeSet::from([
            Scope::Object("doc-1".to_owned()),
            Scope::Object("doc-2".to_owned()),
        ]),
        operations: BTreeSet::from([Operation::Read, Operation::Write]),
        duration: Duration::ExpiresAt(1000),
        delegation: Delegation {
            may_delegate: true,
            may_redelegate: false,
        },
        parent: None,
    }
}

fn valid_child(id: &str) -> Grant {
    Grant {
        id: GrantId(id.to_owned()),
        issuer: "alice".to_owned(),
        subject: Subject::Identity("bob".to_owned()),
        scopes: BTreeSet::from([Scope::Object("doc-1".to_owned())]),
        operations: BTreeSet::from([Operation::Read]),
        duration: Duration::ExpiresAt(800),
        delegation: Delegation::default(),
        parent: Some(GrantId("root-1".to_owned())),
    }
}

#[test]
fn delegated_grant_attenuation_and_cascading_revocation() {
    let mut set = GrantSet::new();
    set.insert_root(delegable_root()).unwrap();

    let alice = requester("alice");
    let bob = requester("bob");
    let charlie = requester("charlie");

    // Wrong delegator rejected.
    assert_eq!(
        set.insert_delegated(valid_child("c-wrong-del"), &charlie, 100),
        Err(GrantError::DelegatorNotSubject)
    );

    // Wider scope rejected.
    let mut wider = valid_child("c-wider");
    wider.scopes.insert(Scope::Object("doc-3".to_owned()));
    assert_eq!(
        set.insert_delegated(wider, &alice, 100),
        Err(GrantError::WiderScope)
    );

    // Extra operation rejected.
    let mut extra_op = valid_child("c-extra-op");
    extra_op.operations.insert(Operation::Append);
    assert_eq!(
        set.insert_delegated(extra_op, &alice, 100),
        Err(GrantError::ExtraOperation(Operation::Append))
    );

    // Later expiry rejected.
    let mut later = valid_child("c-later");
    later.duration = Duration::ExpiresAt(1001);
    assert_eq!(
        set.insert_delegated(later, &alice, 100),
        Err(GrantError::LaterExpiry)
    );

    // Redelegation rejected when parent has may_redelegate = false.
    let mut redeleg = valid_child("c-redeleg");
    redeleg.delegation.may_delegate = true;
    assert_eq!(
        set.insert_delegated(redeleg, &alice, 100),
        Err(GrantError::RedelegationNotAllowed)
    );

    // Valid attenuated child succeeds and authorizes bob.
    let child_id = GrantId("c-ok".to_owned());
    set.insert_delegated(valid_child("c-ok"), &alice, 100)
        .unwrap();
    let bob_req = AccessRequest {
        requester: Some(&bob),
        object: "doc-1",
        collection: None,
        operation: Operation::Read,
        now: 800,
    };
    assert_eq!(set.authorize(&bob_req), Decision::Allow(child_id.clone()));

    // Revoking root cascades immediately to child.
    assert!(set.revoke(&GrantId("root-1".to_owned())));
    assert!(!set.is_live(&child_id, 500));
    assert_eq!(set.authorize(&bob_req), Decision::Deny);
}

#[test]
fn public_grants_reject_write_and_delegation_and_allow_anonymous_read() {
    let mut pub_write = Grant {
        id: GrantId("pub-bad-op".to_owned()),
        issuer: "owner".to_owned(),
        subject: Subject::Public,
        scopes: BTreeSet::from([Scope::Object("doc-pub".to_owned())]),
        operations: BTreeSet::from([Operation::Read, Operation::Write]),
        duration: Duration::Standing,
        delegation: Delegation::default(),
        parent: None,
    };
    assert_eq!(
        pub_write.validate(),
        Err(GrantError::PublicOperation(Operation::Write))
    );

    pub_write.operations = BTreeSet::from([Operation::Read]);
    pub_write.delegation.may_delegate = true;
    assert_eq!(pub_write.validate(), Err(GrantError::PublicDelegation));

    pub_write.delegation.may_delegate = false;
    let mut set = GrantSet::new();
    set.insert_root(pub_write).unwrap();
    let anon_req = AccessRequest {
        requester: None,
        object: "doc-pub",
        collection: None,
        operation: Operation::Read,
        now: 123,
    };
    assert_eq!(
        set.authorize(&anon_req),
        Decision::Allow(GrantId("pub-bad-op".to_owned()))
    );
}

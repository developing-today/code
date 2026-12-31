//! Selective-sharing grant delegation, attenuation, cascading revocation, and
//! root-issuer authority tests for `id-grants` (Refs #5799, Refs #14790).

use std::collections::BTreeSet;
use std::error::Error;

use id_grants::{
    AccessRequest, Decision, Delegation, Duration, Grant, GrantError, GrantId, GrantSet, Operation,
    Requester, Scope, Subject,
};

fn root_grant(id: &str, subject: &str, delegation: Delegation, duration: Duration) -> Grant {
    Grant {
        id: GrantId(id.to_owned()),
        issuer: "owner-root".to_owned(),
        subject: Subject::Identity(subject.to_owned()),
        scopes: BTreeSet::from([
            Scope::Object("doc-alpha".to_owned()),
            Scope::Object("doc-beta".to_owned()),
        ]),
        operations: BTreeSet::from([Operation::Read, Operation::Subscribe]),
        duration,
        delegation,
        parent: None,
    }
}

#[test]
fn delegated_grant_attenuates_scope_and_cascades_revocation_from_root() -> Result<(), Box<dyn Error>>
{
    let mut set = GrantSet::new();
    let root_id = GrantId("g-root".to_owned());
    set.insert_root(root_grant(
        "g-root",
        "alice",
        Delegation {
            may_delegate: true,
            may_redelegate: false,
        },
        Duration::ExpiresAt(1_000),
    ))?;

    let alice = Requester {
        identity: "alice".to_owned(),
        groups: BTreeSet::new(),
    };
    let bob = Requester {
        identity: "bob".to_owned(),
        groups: BTreeSet::new(),
    };

    let child_id = GrantId("g-child".to_owned());
    let child = Grant {
        id: child_id.clone(),
        issuer: "alice".to_owned(),
        subject: Subject::Identity("bob".to_owned()),
        scopes: BTreeSet::from([Scope::Object("doc-alpha".to_owned())]),
        operations: BTreeSet::from([Operation::Read]),
        duration: Duration::ExpiresAt(800),
        delegation: Delegation::default(),
        parent: Some(root_id.clone()),
    };
    set.insert_delegated(child, &alice, 100)?;

    assert_eq!(set.len(), 2);
    assert_eq!(set.live_count(500), 2);

    let bob_read_alpha = AccessRequest {
        requester: Some(&bob),
        object: "doc-alpha",
        collection: None,
        operation: Operation::Read,
        now: 500,
    };
    assert_eq!(
        set.authorize(&bob_read_alpha),
        Decision::Allow(child_id.clone())
    );
    assert_eq!(
        set.authorize_rooted_in(&bob_read_alpha, "owner-root"),
        Decision::Allow(child_id.clone())
    );
    assert_eq!(
        set.authorize_rooted_in(&bob_read_alpha, "other-owner"),
        Decision::Deny
    );

    // Child only holds doc-alpha; doc-beta must be denied.
    let bob_read_beta = AccessRequest {
        object: "doc-beta",
        ..bob_read_alpha
    };
    assert_eq!(set.authorize(&bob_read_beta), Decision::Deny);

    // Revoking the root grant cascades immediately to the delegated child.
    assert!(set.revoke(&root_id));
    assert_eq!(set.revoked_count(), 1);
    assert!(!set.is_live(&child_id, 500));
    assert_eq!(set.authorize(&bob_read_alpha), Decision::Deny);
    Ok(())
}

#[test]
fn non_delegatable_parent_and_redelegate_without_delegate_are_rejected()
-> Result<(), Box<dyn Error>> {
    let invalid_delegation = root_grant(
        "g-invalid-flag",
        "alice",
        Delegation {
            may_delegate: false,
            may_redelegate: true,
        },
        Duration::Standing,
    );
    assert!(invalid_delegation.validate().is_err());

    let mut set = GrantSet::new();
    let root_id = GrantId("g-nodeleg".to_owned());
    set.insert_root(root_grant(
        "g-nodeleg",
        "alice",
        Delegation::default(),
        Duration::Standing,
    ))?;

    let alice = Requester {
        identity: "alice".to_owned(),
        groups: BTreeSet::new(),
    };
    let attempt = Grant {
        id: GrantId("g-bad-child".to_owned()),
        issuer: "alice".to_owned(),
        subject: Subject::Identity("bob".to_owned()),
        scopes: BTreeSet::from([Scope::Object("doc-alpha".to_owned())]),
        operations: BTreeSet::from([Operation::Read]),
        duration: Duration::Standing,
        delegation: Delegation::default(),
        parent: Some(root_id),
    };
    let err = set.insert_delegated(attempt, &alice, 100);
    assert!(err.is_err());
    assert_ne!(err, Err(GrantError::UnknownParent));
    Ok(())
}

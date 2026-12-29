//! Capability grant expiry boundary, delegation attenuation, and non-matching
//! root-authority isolation tests for `id-grants` (Refs #4403, #3447).

use std::collections::BTreeSet;

use id_grants::{
    AccessRequest, Decision, Delegation, Duration, Grant, GrantId, GrantSet, Operation, Requester,
    Scope, Subject,
};

fn requester(identity: &str) -> Requester {
    Requester {
        identity: identity.to_owned(),
        groups: BTreeSet::new(),
    }
}

#[test]
fn expiring_grant_allows_before_deadline_and_denies_at_or_after_expiry() -> Result<(), String> {
    let mut set = GrantSet::new();
    let alice = requester("alice");

    let timed = Grant {
        id: GrantId("timed-0205z".to_owned()),
        issuer: "owner".to_owned(),
        subject: Subject::Identity("alice".to_owned()),
        scopes: BTreeSet::from([Scope::Object("doc-timed".to_owned())]),
        operations: BTreeSet::from([Operation::Read]),
        duration: Duration::ExpiresAt(1_000),
        delegation: Delegation::default(),
        parent: None,
    };
    set.insert_root(timed)
        .map_err(|err| format!("insert timed root grant failed: {err:?}"))?;

    let before = AccessRequest {
        requester: Some(&alice),
        object: "doc-timed",
        collection: None,
        operation: Operation::Read,
        now: 999,
    };
    if set.authorize(&before) != Decision::Allow(GrantId("timed-0205z".to_owned())) {
        return Err("grant was denied strictly before ExpiresAt deadline".to_owned());
    }
    if !set.is_live(&GrantId("timed-0205z".to_owned()), 999) {
        return Err("is_live returned false before ExpiresAt deadline".to_owned());
    }

    let after = AccessRequest {
        requester: Some(&alice),
        object: "doc-timed",
        collection: None,
        operation: Operation::Read,
        now: 1_001,
    };
    if set.authorize(&after) != Decision::Deny {
        return Err("expired grant was erroneously allowed after deadline".to_owned());
    }
    if set.is_live(&GrantId("timed-0205z".to_owned()), 1_001) {
        return Err("is_live returned true after ExpiresAt deadline".to_owned());
    }
    Ok(())
}

#[test]
fn delegation_rejects_unprivileged_parent_and_isolates_root_issuer_authority() -> Result<(), String>
{
    let mut set = GrantSet::new();
    let alice = requester("alice");
    let bob = requester("bob");

    // Non-delegable root grant must refuse any delegated child.
    let non_delegable = Grant {
        id: GrantId("root-nodel".to_owned()),
        issuer: "owner".to_owned(),
        subject: Subject::Identity("alice".to_owned()),
        scopes: BTreeSet::from([Scope::Object("doc-locked".to_owned())]),
        operations: BTreeSet::from([Operation::Read]),
        duration: Duration::Standing,
        delegation: Delegation::default(),
        parent: None,
    };
    set.insert_root(non_delegable)
        .map_err(|err| format!("insert root-nodel failed: {err:?}"))?;

    let illegal_child = Grant {
        id: GrantId("child-illegal".to_owned()),
        issuer: "alice".to_owned(),
        subject: Subject::Identity("bob".to_owned()),
        scopes: BTreeSet::from([Scope::Object("doc-locked".to_owned())]),
        operations: BTreeSet::from([Operation::Read]),
        duration: Duration::Standing,
        delegation: Delegation::default(),
        parent: Some(GrantId("root-nodel".to_owned())),
    };
    if set.insert_delegated(illegal_child, &alice, 100).is_ok() {
        return Err("delegation from non-delegable parent unexpectedly succeeded".to_owned());
    }

    // Delegable root grant allows child rooted in "owner", but denies under unrelated root "other".
    let delegable = Grant {
        id: GrantId("root-del".to_owned()),
        issuer: "owner".to_owned(),
        subject: Subject::Identity("alice".to_owned()),
        scopes: BTreeSet::from([Scope::Object("doc-shared".to_owned())]),
        operations: BTreeSet::from([Operation::Read]),
        duration: Duration::ExpiresAt(2_000),
        delegation: Delegation {
            may_delegate: true,
            may_redelegate: false,
        },
        parent: None,
    };
    let child = Grant {
        id: GrantId("child-ok".to_owned()),
        issuer: "alice".to_owned(),
        subject: Subject::Identity("bob".to_owned()),
        scopes: BTreeSet::from([Scope::Object("doc-shared".to_owned())]),
        operations: BTreeSet::from([Operation::Read]),
        duration: Duration::ExpiresAt(1_500),
        delegation: Delegation::default(),
        parent: Some(GrantId("root-del".to_owned())),
    };
    set.insert_root(delegable)
        .map_err(|err| format!("insert root-del failed: {err:?}"))?;
    set.insert_delegated(child, &alice, 100)
        .map_err(|err| format!("insert child-ok failed: {err:?}"))?;

    let bob_req = AccessRequest {
        requester: Some(&bob),
        object: "doc-shared",
        collection: None,
        operation: Operation::Read,
        now: 500,
    };
    if set.authorize_rooted_in(&bob_req, "owner") != Decision::Allow(GrantId("child-ok".to_owned()))
    {
        return Err("child-ok denied under authentic root issuer".to_owned());
    }
    if set.authorize_rooted_in(&bob_req, "untrusted-root") != Decision::Deny {
        return Err("child-ok erroneously allowed under unrelated root issuer".to_owned());
    }
    Ok(())
}

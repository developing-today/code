//! Public-share constraints, snapshot-once consumption, expiry boundaries, and
//! cascading revocation contract tests for `id-grants` (Refs #5799, Refs #14790).

use std::collections::BTreeSet;

use id_grants::{
    AccessRequest, Decision, Delegation, Duration, Grant, GrantId, GrantSet, Operation, Requester,
    Scope, Subject,
};

fn req_user(id: &str) -> Requester {
    Requester {
        identity: id.to_owned(),
        groups: BTreeSet::new(),
    }
}

#[test]
fn public_share_allows_anonymous_read_and_forbids_write_or_delegation() -> Result<(), String> {
    let bad_write = Grant {
        id: GrantId("pub-write".to_owned()),
        issuer: "owner".to_owned(),
        subject: Subject::Public,
        scopes: BTreeSet::from([Scope::Object("doc-pub".to_owned())]),
        operations: BTreeSet::from([Operation::Read, Operation::Write]),
        duration: Duration::Standing,
        delegation: Delegation::default(),
        parent: None,
    };
    if bad_write.validate().is_ok() {
        return Err("public grant with Operation::Write must fail validation".to_owned());
    }

    let bad_delegate = Grant {
        id: GrantId("pub-del".to_owned()),
        issuer: "owner".to_owned(),
        subject: Subject::Public,
        scopes: BTreeSet::from([Scope::Object("doc-pub".to_owned())]),
        operations: BTreeSet::from([Operation::Read]),
        duration: Duration::Standing,
        delegation: Delegation {
            may_delegate: true,
            may_redelegate: false,
        },
        parent: None,
    };
    if bad_delegate.validate().is_ok() {
        return Err("public grant with may_delegate=true must fail validation".to_owned());
    }

    let valid_pub = Grant {
        id: GrantId("pub-read".to_owned()),
        issuer: "owner".to_owned(),
        subject: Subject::Public,
        scopes: BTreeSet::from([Scope::Object("doc-pub".to_owned())]),
        operations: BTreeSet::from([Operation::Read]),
        duration: Duration::Standing,
        delegation: Delegation::default(),
        parent: None,
    };

    let mut set = GrantSet::new();
    set.insert_root(valid_pub)
        .map_err(|e| format!("insert valid public grant failed: {e:?}"))?;

    let anon_read = AccessRequest {
        requester: None,
        object: "doc-pub",
        collection: None,
        operation: Operation::Read,
        now: 500,
    };
    if set.authorize(&anon_read) != Decision::Allow(GrantId("pub-read".to_owned())) {
        return Err("anonymous read on public grant was denied".to_owned());
    }

    let anon_write = AccessRequest {
        requester: None,
        object: "doc-pub",
        collection: None,
        operation: Operation::Write,
        now: 500,
    };
    if set.authorize(&anon_write) != Decision::Deny {
        return Err("anonymous write on public read-only grant was allowed".to_owned());
    }
    Ok(())
}

#[test]
fn snapshot_once_consumption_and_cascading_revocation() -> Result<(), String> {
    let mut set = GrantSet::new();
    let alice = req_user("alice");
    let bob = req_user("bob");

    let snap = Grant {
        id: GrantId("snap-1".to_owned()),
        issuer: "owner".to_owned(),
        subject: Subject::Identity("alice".to_owned()),
        scopes: BTreeSet::from([Scope::Object("report-1".to_owned())]),
        operations: BTreeSet::from([Operation::Read]),
        duration: Duration::SnapshotOnce,
        delegation: Delegation::default(),
        parent: None,
    };
    set.insert_root(snap)
        .map_err(|e| format!("insert snapshot_once failed: {e:?}"))?;

    let snap_req = AccessRequest {
        requester: Some(&alice),
        object: "report-1",
        collection: None,
        operation: Operation::Read,
        now: 100,
    };
    if set.authorize(&snap_req) != Decision::Allow(GrantId("snap-1".to_owned())) {
        return Err("unconsumed snapshot_once grant was denied".to_owned());
    }
    if !set.consume_snapshot(&GrantId("snap-1".to_owned())) || set.consumed_count() != 1 {
        return Err("consume_snapshot did not mark snapshot_once as consumed".to_owned());
    }
    if set.authorize(&snap_req) != Decision::Deny {
        return Err("consumed snapshot_once grant was still allowed".to_owned());
    }

    // Delegated chain: owner -> alice -> bob; revoking root cascades to bob.
    let root = Grant {
        id: GrantId("root-a".to_owned()),
        issuer: "owner".to_owned(),
        subject: Subject::Identity("alice".to_owned()),
        scopes: BTreeSet::from([Scope::Object("doc-x".to_owned())]),
        operations: BTreeSet::from([Operation::Read]),
        duration: Duration::ExpiresAt(1_000),
        delegation: Delegation {
            may_delegate: true,
            may_redelegate: false,
        },
        parent: None,
    };
    let child = Grant {
        id: GrantId("child-b".to_owned()),
        issuer: "alice".to_owned(),
        subject: Subject::Identity("bob".to_owned()),
        scopes: BTreeSet::from([Scope::Object("doc-x".to_owned())]),
        operations: BTreeSet::from([Operation::Read]),
        duration: Duration::ExpiresAt(900),
        delegation: Delegation::default(),
        parent: Some(GrantId("root-a".to_owned())),
    };
    set.insert_root(root)
        .map_err(|e| format!("insert root-a failed: {e:?}"))?;
    set.insert_delegated(child, &alice, 100)
        .map_err(|e| format!("insert child-b failed: {e:?}"))?;

    let bob_req = AccessRequest {
        requester: Some(&bob),
        object: "doc-x",
        collection: None,
        operation: Operation::Read,
        now: 200,
    };
    if set.authorize_rooted_in(&bob_req, "owner") != Decision::Allow(GrantId("child-b".to_owned()))
    {
        return Err("delegated child-b was not authorized before revocation".to_owned());
    }

    if !set.revoke(&GrantId("root-a".to_owned())) || set.revoked_count() == 0 {
        return Err("revoke(root-a) failed".to_owned());
    }
    if set.authorize(&bob_req) != Decision::Deny
        || set.is_live(&GrantId("child-b".to_owned()), 200)
    {
        return Err("revoking root-a did not cascade to child-b".to_owned());
    }
    Ok(())
}

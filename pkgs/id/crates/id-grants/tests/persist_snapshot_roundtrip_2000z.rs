//! Integration tests for `id_grants::persist` snapshot round-trips and load re-validation.
//!
//! Refs #5799, #14790.

use std::collections::BTreeSet;

use id_grants::{
    AccessRequest, Decision, Delegation, Duration, Grant, GrantError, GrantId, GrantSet,
    GrantSetSnapshot, LoadError, Operation, Requester, SNAPSHOT_FORMAT, Scope, Subject,
};

fn make_root(id: &str, subject: Subject, duration: Duration, may_delegate: bool) -> Grant {
    Grant {
        id: GrantId(id.to_owned()),
        issuer: "owner".to_owned(),
        subject,
        scopes: BTreeSet::from([Scope::Object("doc-alpha".to_owned())]),
        operations: BTreeSet::from([Operation::Read]),
        duration,
        delegation: Delegation {
            may_delegate,
            may_redelegate: false,
        },
        parent: None,
    }
}

fn make_child(id: &str, parent: &str, issuer: &str, subject: Subject) -> Grant {
    Grant {
        id: GrantId(id.to_owned()),
        issuer: issuer.to_owned(),
        subject,
        scopes: BTreeSet::from([Scope::Object("doc-alpha".to_owned())]),
        operations: BTreeSet::from([Operation::Read]),
        duration: Duration::Standing,
        delegation: Delegation::default(),
        parent: Some(GrantId(parent.to_owned())),
    }
}

#[test]
fn snapshot_json_roundtrip_preserves_ordering_revocations_and_consumed_state() {
    let mut set = GrantSet::new();
    let root = make_root(
        "g-root",
        Subject::Identity("alice".to_owned()),
        Duration::Standing,
        true,
    );
    let once = make_root("g-once", Subject::Public, Duration::SnapshotOnce, false);
    assert!(set.insert_root(root).is_ok());
    assert!(set.insert_root(once).is_ok());

    let delegator = Requester {
        identity: "alice".to_owned(),
        groups: BTreeSet::new(),
    };
    let child = make_child(
        "g-child",
        "g-root",
        "alice",
        Subject::Identity("bob".to_owned()),
    );
    assert!(set.insert_delegated(child, &delegator, 100).is_ok());

    assert!(set.consume_snapshot(&GrantId("g-once".to_owned())));
    assert!(set.revoke(&GrantId("g-child".to_owned())));

    let snapshot = set.to_snapshot();
    assert!(snapshot.is_supported_format());
    assert_eq!(snapshot.format, SNAPSHOT_FORMAT);
    assert_eq!(snapshot.grant_count(), 3);
    assert_eq!(snapshot.root_count(), 2);
    assert_eq!(snapshot.delegated_count(), 1);
    assert_eq!(snapshot.revoked_count(), 1);
    assert_eq!(snapshot.consumed_count(), 1);

    let root_pos = snapshot
        .grants
        .iter()
        .position(|g| g.id == GrantId("g-root".to_owned()));
    let child_pos = snapshot
        .grants
        .iter()
        .position(|g| g.id == GrantId("g-child".to_owned()));
    assert!(root_pos < child_pos);

    let encoded = serde_json::to_string(&snapshot);
    assert!(encoded.is_ok());
    let Ok(json) = encoded else {
        return;
    };
    let decoded: Result<GrantSetSnapshot, _> = serde_json::from_str(&json);
    assert!(decoded.is_ok());
    let Ok(parsed_snapshot) = decoded else {
        return;
    };

    let reloaded = GrantSet::from_snapshot(parsed_snapshot);
    assert!(reloaded.is_ok());
    let Ok(loaded) = reloaded else {
        return;
    };
    assert_eq!(loaded, set);

    let alice_req = AccessRequest {
        requester: Some(&delegator),
        object: "doc-alpha",
        collection: None,
        operation: Operation::Read,
        now: 150,
    };
    assert_eq!(
        loaded.authorize(&alice_req),
        Decision::Allow(GrantId("g-root".to_owned()))
    );

    let bob = Requester {
        identity: "bob".to_owned(),
        groups: BTreeSet::new(),
    };
    let bob_req = AccessRequest {
        requester: Some(&bob),
        object: "doc-alpha",
        collection: None,
        operation: Operation::Read,
        now: 150,
    };
    assert_eq!(loaded.authorize(&bob_req), Decision::Deny);

    let anon_req = AccessRequest {
        requester: None,
        object: "doc-alpha",
        collection: None,
        operation: Operation::Read,
        now: 150,
    };
    assert_eq!(loaded.authorize(&anon_req), Decision::Deny);
}

#[test]
fn from_snapshot_loads_child_before_parent_and_rejects_widened_child() {
    let root = make_root(
        "g-root",
        Subject::Identity("alice".to_owned()),
        Duration::Standing,
        true,
    );
    let child = make_child(
        "g-child",
        "g-root",
        "alice",
        Subject::Identity("bob".to_owned()),
    );

    // Out-of-order input (child listed before parent) must load cleanly.
    let unordered = GrantSetSnapshot {
        format: SNAPSHOT_FORMAT,
        grants: vec![child.clone(), root.clone()],
        revoked: BTreeSet::new(),
        consumed: BTreeSet::new(),
    };
    let loaded = GrantSet::from_snapshot(unordered);
    assert!(loaded.is_ok());
    if let Ok(set) = loaded {
        let reordered = set.to_snapshot();
        assert_eq!(reordered.grants[0].id, GrantId("g-root".to_owned()));
        assert_eq!(reordered.grants[1].id, GrantId("g-child".to_owned()));
    }

    // Tampered child widening operations beyond parent must be rejected on load.
    let mut widened = child;
    widened.operations.insert(Operation::Write);
    let bad_snapshot = GrantSetSnapshot {
        format: SNAPSHOT_FORMAT,
        grants: vec![root, widened],
        revoked: BTreeSet::new(),
        consumed: BTreeSet::new(),
    };
    assert_eq!(
        GrantSet::from_snapshot(bad_snapshot),
        Err(LoadError::Invalid(
            GrantId("g-child".to_owned()),
            GrantError::ExtraOperation(Operation::Write),
        ))
    );
}

#[test]
fn from_snapshot_rejects_unknown_format_duplicates_cycles_and_bad_references() {
    let root = make_root(
        "g-root",
        Subject::Identity("alice".to_owned()),
        Duration::Standing,
        true,
    );

    // 1. Unknown snapshot format
    let bad_fmt = GrantSetSnapshot {
        format: SNAPSHOT_FORMAT + 1,
        grants: vec![root.clone()],
        revoked: BTreeSet::new(),
        consumed: BTreeSet::new(),
    };
    assert!(!bad_fmt.is_supported_format());
    let err = GrantSet::from_snapshot(bad_fmt);
    assert_eq!(err, Err(LoadError::UnknownFormat(SNAPSHOT_FORMAT + 1)));
    if let Err(e) = err {
        assert_eq!(e.code(), "unknown_format");
        assert_eq!(e.grant_id(), None);
    }

    // 2. Duplicate grant ID
    let dup = GrantSetSnapshot {
        format: SNAPSHOT_FORMAT,
        grants: vec![root.clone(), root.clone()],
        revoked: BTreeSet::new(),
        consumed: BTreeSet::new(),
    };
    assert_eq!(
        GrantSet::from_snapshot(dup),
        Err(LoadError::DuplicateId(GrantId("g-root".to_owned())))
    );

    // 3. Orphan parent reference
    let orphan = make_child(
        "g-orphan",
        "g-missing",
        "alice",
        Subject::Identity("bob".to_owned()),
    );
    let orphan_snap = GrantSetSnapshot {
        format: SNAPSHOT_FORMAT,
        grants: vec![orphan],
        revoked: BTreeSet::new(),
        consumed: BTreeSet::new(),
    };
    assert_eq!(
        GrantSet::from_snapshot(orphan_snap),
        Err(LoadError::UnknownParent(GrantId("g-orphan".to_owned())))
    );

    // 4. Parent cycle
    let cyc_a = make_child(
        "cyc-a",
        "cyc-b",
        "alice",
        Subject::Identity("bob".to_owned()),
    );
    let cyc_b = make_child(
        "cyc-b",
        "cyc-a",
        "bob",
        Subject::Identity("alice".to_owned()),
    );
    let cyc_snap = GrantSetSnapshot {
        format: SNAPSHOT_FORMAT,
        grants: vec![cyc_a, cyc_b],
        revoked: BTreeSet::new(),
        consumed: BTreeSet::new(),
    };
    assert_eq!(
        GrantSet::from_snapshot(cyc_snap),
        Err(LoadError::UnknownParent(GrantId("cyc-a".to_owned())))
    );

    // 5. Unknown ID in revoked set
    let unknown_revoked = GrantSetSnapshot {
        format: SNAPSHOT_FORMAT,
        grants: vec![root.clone()],
        revoked: BTreeSet::from([GrantId("g-ghost".to_owned())]),
        consumed: BTreeSet::new(),
    };
    assert_eq!(
        GrantSet::from_snapshot(unknown_revoked),
        Err(LoadError::UnknownId(GrantId("g-ghost".to_owned())))
    );

    // 6. Standing grant listed in consumed set
    let not_once = GrantSetSnapshot {
        format: SNAPSHOT_FORMAT,
        grants: vec![root],
        revoked: BTreeSet::new(),
        consumed: BTreeSet::from([GrantId("g-root".to_owned())]),
    };
    assert_eq!(
        GrantSet::from_snapshot(not_once),
        Err(LoadError::NotSnapshotOnce(GrantId("g-root".to_owned())))
    );
}

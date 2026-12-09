#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_grants::{
    AccessRequest, Decision, Delegation, Duration, Grant, GrantId, GrantSet, GrantSetSnapshot,
    LoadError, Operation, Requester, SNAPSHOT_FORMAT, Scope, Subject,
};

#[test]
fn snapshot_round_trips_live_revoked_and_consumed_grants() {
    let mut set = GrantSet::new();
    set.insert_root(Grant {
        id: GrantId("g-live".to_owned()),
        issuer: "owner".to_owned(),
        subject: Subject::Identity("alice".to_owned()),
        scopes: BTreeSet::from([Scope::Object("o1".to_owned())]),
        operations: BTreeSet::from([Operation::Read]),
        duration: Duration::Standing,
        delegation: Delegation::default(),
        parent: None,
    })
    .unwrap();
    set.insert_root(Grant {
        id: GrantId("g-rev".to_owned()),
        issuer: "owner".to_owned(),
        subject: Subject::Identity("alice".to_owned()),
        scopes: BTreeSet::from([Scope::Object("o2".to_owned())]),
        operations: BTreeSet::from([Operation::Read]),
        duration: Duration::Standing,
        delegation: Delegation::default(),
        parent: None,
    })
    .unwrap();
    set.insert_root(Grant {
        id: GrantId("g-snap".to_owned()),
        issuer: "owner".to_owned(),
        subject: Subject::Identity("alice".to_owned()),
        scopes: BTreeSet::from([Scope::Object("o3".to_owned())]),
        operations: BTreeSet::from([Operation::Read]),
        duration: Duration::SnapshotOnce,
        delegation: Delegation::default(),
        parent: None,
    })
    .unwrap();
    set.revoke(&GrantId("g-rev".to_owned()));
    set.consume_snapshot(&GrantId("g-snap".to_owned()));

    let snap = set.to_snapshot();
    assert_eq!(snap.format, SNAPSHOT_FORMAT);
    let encoded = serde_json::to_string(&snap).unwrap();
    let decoded: GrantSetSnapshot = serde_json::from_str(&encoded).unwrap();
    let restored = GrantSet::from_snapshot(decoded).unwrap();
    assert_eq!(restored, set);

    let alice = Requester {
        identity: "alice".to_owned(),
        groups: BTreeSet::new(),
    };
    assert_eq!(
        restored.authorize(&AccessRequest {
            requester: Some(&alice),
            object: "o1",
            collection: None,
            operation: Operation::Read,
            now: 10,
        }),
        Decision::Allow(GrantId("g-live".to_owned()))
    );
    assert_eq!(
        restored.authorize(&AccessRequest {
            requester: Some(&alice),
            object: "o2",
            collection: None,
            operation: Operation::Read,
            now: 10,
        }),
        Decision::Deny
    );
}

#[test]
fn from_snapshot_rejects_unsupported_format_version() {
    let mut snap = GrantSet::new().to_snapshot();
    snap.format = SNAPSHOT_FORMAT + 99;
    assert!(matches!(
        GrantSet::from_snapshot(snap),
        Err(LoadError::UnsupportedFormat(_))
    ));
}

#[test]
fn from_snapshot_rejects_dangling_revoked_id() {
    let mut snap = GrantSet::new().to_snapshot();
    snap.revoked.insert(GrantId("ghost".to_owned()));
    assert!(GrantSet::from_snapshot(snap).is_err());
}

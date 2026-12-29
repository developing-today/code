#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_grants::{
    Delegation, Duration, Grant, GrantId, GrantSet, GrantSetSnapshot, LoadError, Operation,
    SNAPSHOT_FORMAT, Scope, Subject,
};

#[test]
fn grant_set_snapshot_roundtrips_through_json_and_rejects_unknown_format() {
    assert_eq!(SNAPSHOT_FORMAT, 1);

    let mut set = GrantSet::new();
    set.insert_root(Grant {
        id: GrantId("root-1".to_owned()),
        issuer: "owner".to_owned(),
        subject: Subject::Public,
        scopes: BTreeSet::from([Scope::Object("obj-a".to_owned())]),
        operations: BTreeSet::from([Operation::Read]),
        duration: Duration::Standing,
        delegation: Delegation::default(),
        parent: None,
    })
    .unwrap();

    let snap = set.to_snapshot();
    assert_eq!(snap.format, SNAPSHOT_FORMAT);
    let json = serde_json::to_string(&snap).unwrap();
    let decoded: GrantSetSnapshot = serde_json::from_str(&json).unwrap();
    let restored = GrantSet::from_snapshot(decoded).unwrap();
    assert_eq!(restored, set);

    let mut bad = snap;
    bad.format = 999;
    assert_eq!(
        GrantSet::from_snapshot(bad),
        Err(LoadError::UnknownFormat(999))
    );
}

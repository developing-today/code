//! Contract tests for `id_grants::persist` snapshot lifecycle (#5799, #14790).

use std::collections::BTreeSet;

use id_grants::{
    Delegation, Duration, Grant, GrantError, GrantId, GrantSet, GrantSetSnapshot, LoadError,
    Operation, SNAPSHOT_FORMAT, Scope, Subject,
};

fn make_root(id: &str, subject: &str, duration: Duration, may_delegate: bool) -> Grant {
    Grant {
        id: GrantId(id.to_owned()),
        issuer: "owner".to_owned(),
        subject: Subject::Identity(subject.to_owned()),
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

fn make_child(id: &str, issuer: &str, subject: &str, parent: &str) -> Grant {
    Grant {
        id: GrantId(id.to_owned()),
        issuer: issuer.to_owned(),
        subject: Subject::Identity(subject.to_owned()),
        scopes: BTreeSet::from([Scope::Object("doc-alpha".to_owned())]),
        operations: BTreeSet::from([Operation::Read]),
        duration: Duration::Standing,
        delegation: Delegation::default(),
        parent: Some(GrantId(parent.to_owned())),
    }
}

#[test]
fn out_of_order_snapshot_loads_and_reemits_parents_before_children() {
    let root = make_root("g-root", "alice", Duration::Standing, true);
    let child = make_child("g-child", "alice", "bob", "g-root");
    let once = make_root("g-once", "carol", Duration::SnapshotOnce, false);

    // Supply child before parent to verify topological loading.
    let snapshot = GrantSetSnapshot {
        format: SNAPSHOT_FORMAT,
        grants: vec![child, once, root],
        revoked: BTreeSet::from([GrantId("g-child".to_owned())]),
        consumed: BTreeSet::from([GrantId("g-once".to_owned())]),
    };

    assert!(snapshot.is_supported_format());
    assert!(!snapshot.is_empty());
    assert_eq!(snapshot.grant_count(), 3);
    assert_eq!(snapshot.root_count(), 2);
    assert_eq!(snapshot.delegated_count(), 1);
    assert_eq!(snapshot.revoked_count(), 1);
    assert_eq!(snapshot.consumed_count(), 1);

    let loaded = GrantSet::from_snapshot(snapshot);
    assert!(loaded.is_ok());
    if let Ok(set) = loaded {
        let emitted = set.to_snapshot();
        assert_eq!(emitted.format, SNAPSHOT_FORMAT);
        assert_eq!(emitted.grant_count(), 3);
        let root_pos = emitted
            .grants
            .iter()
            .position(|g| g.id == GrantId("g-root".to_owned()));
        let child_pos = emitted
            .grants
            .iter()
            .position(|g| g.id == GrantId("g-child".to_owned()));
        assert!(root_pos.is_some());
        assert!(child_pos.is_some());
        if let (Some(r), Some(c)) = (root_pos, child_pos) {
            assert!(
                r < c,
                "parent must precede delegated child in to_snapshot()"
            );
        }
    }
}

#[test]
fn snapshot_json_round_trip_and_deny_unknown_fields() {
    let root = make_root("g-json", "alice", Duration::Standing, false);
    let snapshot = GrantSetSnapshot {
        format: SNAPSHOT_FORMAT,
        grants: vec![root],
        revoked: BTreeSet::new(),
        consumed: BTreeSet::new(),
    };

    let json_text = serde_json::to_string(&snapshot);
    assert!(json_text.is_ok());
    if let Ok(raw) = json_text {
        let parsed: Result<GrantSetSnapshot, serde_json::Error> = serde_json::from_str(&raw);
        assert_eq!(parsed.ok(), Some(snapshot));
    }

    let with_unknown = r#"{"format":1,"grants":[],"revoked":[],"consumed":[],"extra":true}"#;
    let bad: Result<GrantSetSnapshot, serde_json::Error> = serde_json::from_str(with_unknown);
    assert!(bad.is_err());
}

#[test]
fn from_snapshot_rejects_corrupt_format_duplicates_cycles_and_dangling_ids() {
    let root = make_root("g-1", "alice", Duration::Standing, true);

    // 1. Unknown format
    let bad_fmt = GrantSetSnapshot {
        format: SNAPSHOT_FORMAT + 1,
        grants: vec![],
        revoked: BTreeSet::new(),
        consumed: BTreeSet::new(),
    };
    assert_eq!(
        GrantSet::from_snapshot(bad_fmt).err(),
        Some(LoadError::UnknownFormat(SNAPSHOT_FORMAT + 1))
    );

    // 2. Duplicate ID
    let dup = GrantSetSnapshot {
        format: SNAPSHOT_FORMAT,
        grants: vec![root.clone(), root.clone()],
        revoked: BTreeSet::new(),
        consumed: BTreeSet::new(),
    };
    let dup_err = GrantSet::from_snapshot(dup).err();
    assert_eq!(
        dup_err,
        Some(LoadError::DuplicateId(GrantId("g-1".to_owned())))
    );
    if let Some(err) = dup_err {
        assert_eq!(err.code(), "duplicate_id");
        assert_eq!(err.grant_id(), Some(&GrantId("g-1".to_owned())));
    }

    // 3. Missing parent & 2-node parent cycle
    let orphan = make_child("g-orphan", "alice", "bob", "g-missing");
    let orphan_snap = GrantSetSnapshot {
        format: SNAPSHOT_FORMAT,
        grants: vec![orphan],
        revoked: BTreeSet::new(),
        consumed: BTreeSet::new(),
    };
    assert_eq!(
        GrantSet::from_snapshot(orphan_snap).err(),
        Some(LoadError::UnknownParent(GrantId("g-orphan".to_owned())))
    );

    let cyc_a = make_child("g-a", "bob", "alice", "g-b");
    let cyc_b = make_child("g-b", "alice", "bob", "g-a");
    let cycle_snap = GrantSetSnapshot {
        format: SNAPSHOT_FORMAT,
        grants: vec![cyc_a, cyc_b],
        revoked: BTreeSet::new(),
        consumed: BTreeSet::new(),
    };
    let cycle_err = GrantSet::from_snapshot(cycle_snap).err();
    assert!(matches!(cycle_err, Some(LoadError::UnknownParent(_))));

    // 4. Invalid grant (empty scopes)
    let mut empty_scope = root.clone();
    empty_scope.scopes.clear();
    let invalid_snap = GrantSetSnapshot {
        format: SNAPSHOT_FORMAT,
        grants: vec![empty_scope],
        revoked: BTreeSet::new(),
        consumed: BTreeSet::new(),
    };
    assert_eq!(
        GrantSet::from_snapshot(invalid_snap).err(),
        Some(LoadError::Invalid(
            GrantId("g-1".to_owned()),
            GrantError::EmptyScope
        ))
    );

    // 5. Revoked unknown ID
    let unknown_rev = GrantSetSnapshot {
        format: SNAPSHOT_FORMAT,
        grants: vec![root.clone()],
        revoked: BTreeSet::from([GrantId("g-ghost".to_owned())]),
        consumed: BTreeSet::new(),
    };
    assert_eq!(
        GrantSet::from_snapshot(unknown_rev).err(),
        Some(LoadError::UnknownId(GrantId("g-ghost".to_owned())))
    );

    // 6. Consumed non-SnapshotOnce grant
    let not_once = GrantSetSnapshot {
        format: SNAPSHOT_FORMAT,
        grants: vec![root],
        revoked: BTreeSet::new(),
        consumed: BTreeSet::from([GrantId("g-1".to_owned())]),
    };
    let not_once_err = GrantSet::from_snapshot(not_once).err();
    assert_eq!(
        not_once_err,
        Some(LoadError::NotSnapshotOnce(GrantId("g-1".to_owned())))
    );
    if let Some(err) = not_once_err {
        assert_eq!(err.code(), "not_snapshot_once");
        assert_eq!(err.to_string(), "grant g-1 is not snapshot_once");
    }
}

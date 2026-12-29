//! Defensive offline-replay verification suite for `id_core::replication_scope` (Refs #23072).
//!
//! Validates reader-policy partial replication scoping and revocation
//! reconciliation: fail-closed exclusion of unmapped/unregistered objects,
//! offline host freeze (no new objects delivered into a slice), deterministic
//! object-ordered `ScopeExit` emission on revocation, partial revocation across
//! multiple collections, and idempotent repeated `reconcile` calls.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_core::id_shape::{ContentId, HashProfile};
use id_core::partial_replication::{
    Change, DeliveredRef, Grant, IssuerStream, Lifetime, ObjectId, Operations, PlaceholderKey,
    Reference, SourceObject, UpdateKind,
};
use id_core::reader_policy::{CollectionId, GrantChange, Operation, ReaderId, ReaderPolicy};
use id_core::replication_scope::{PolicyScope, reconcile};

const READER: ReaderId = [7; 32];
const OTHER_READER: ReaderId = [8; 32];
const NOTES: CollectionId = [1; 32];
const MAIL: CollectionId = [2; 32];
const UNREGISTERED: CollectionId = [3; 32];

fn make_object(n: u8, refs: Vec<Reference>) -> SourceObject {
    SourceObject {
        id: [n; 32],
        content: ContentId::new(HashProfile::RawBlake3_256, [n; 32]),
        refs,
    }
}

fn make_stream() -> IssuerStream {
    let grant = Grant::new(
        [9; 32],
        Operations {
            read: true,
            subscribe: true,
            write: false,
            append: false,
        },
        Lifetime::Standing,
        false,
    )
    .unwrap();
    IssuerStream::new(grant, PlaceholderKey::derive(&[3; 32], &[9; 32]))
}

#[test]
fn unmapped_and_unregistered_collections_are_never_covered() {
    let policy = ReaderPolicy::from_log(&[
        GrantChange::Register(NOTES),
        GrantChange::Grant {
            reader: READER,
            collection: NOTES,
            operation: Operation::ReadEvents,
        },
        GrantChange::Grant {
            reader: READER,
            collection: UNREGISTERED,
            operation: Operation::ReadEvents,
        },
    ]);
    let collections = BTreeMap::from([([10; 32], NOTES), ([30; 32], UNREGISTERED)]);
    let scope = PolicyScope::new(&policy, READER, |id: &ObjectId| {
        collections.get(id).copied()
    });

    assert!(scope.covers(&[10; 32]));
    assert!(!scope.covers(&[30; 32]));
    assert!(!scope.covers(&[99; 32]));
}

#[test]
fn reader_isolation_and_cross_collection_placeholder_redaction() {
    let objects = vec![
        make_object(
            10,
            vec![Reference {
                field: "parent".to_owned(),
                target: [20; 32],
                optional: false,
            }],
        ),
        make_object(20, Vec::new()),
    ];
    let collections = BTreeMap::from([([10; 32], NOTES), ([20; 32], MAIL)]);
    let policy = ReaderPolicy::from_log(&[
        GrantChange::Register(NOTES),
        GrantChange::Register(MAIL),
        GrantChange::Grant {
            reader: READER,
            collection: NOTES,
            operation: Operation::ReadEvents,
        },
    ]);

    let reader_scope = PolicyScope::new(&policy, READER, |id: &ObjectId| {
        collections.get(id).copied()
    });
    let other_scope = PolicyScope::new(&policy, OTHER_READER, |id: &ObjectId| {
        collections.get(id).copied()
    });

    assert!(reader_scope.covers(&[10; 32]));
    assert!(!reader_scope.covers(&[20; 32]));
    assert!(!other_scope.covers(&[10; 32]));

    let mut stream = make_stream();
    let covers = |id: &ObjectId| reader_scope.covers(id);
    let lookup = |id: &ObjectId| objects.iter().find(|o| o.id == *id);
    let snap = stream.snapshot(0, &objects, &covers, &lookup).unwrap();
    assert_eq!(snap.objects.len(), 1);
    assert_eq!(snap.objects[0].id, [10; 32]);
    assert!(matches!(
        snap.objects[0].refs[0],
        DeliveredRef::Placeholder { .. }
    ));
}

#[test]
fn offline_host_excludes_all_objects_from_new_slice_delivery() {
    let mut policy = ReaderPolicy::from_log(&[
        GrantChange::Register(NOTES),
        GrantChange::Grant {
            reader: READER,
            collection: NOTES,
            operation: Operation::ReadEvents,
        },
    ]);
    policy.set_offline(true);

    let collections = BTreeMap::from([([10; 32], NOTES), ([11; 32], NOTES)]);
    let scope = PolicyScope::new(&policy, READER, |id: &ObjectId| {
        collections.get(id).copied()
    });

    assert!(!scope.covers(&[10; 32]));
    assert!(!scope.covers(&[11; 32]));
}

#[test]
fn reconcile_emits_scope_exits_in_object_order_and_is_idempotent() {
    let objects = vec![
        make_object(12, Vec::new()),
        make_object(10, Vec::new()),
        make_object(11, Vec::new()),
    ];
    let collections = BTreeMap::from([([10; 32], NOTES), ([11; 32], NOTES), ([12; 32], NOTES)]);
    let collection_of = |id: &ObjectId| collections.get(id).copied();

    let mut policy = ReaderPolicy::from_log(&[
        GrantChange::Register(NOTES),
        GrantChange::Grant {
            reader: READER,
            collection: NOTES,
            operation: Operation::ReadEvents,
        },
    ]);
    let mut stream = make_stream();
    {
        let scope = PolicyScope::new(&policy, READER, collection_of);
        let covers = |id: &ObjectId| scope.covers(id);
        let lookup = |id: &ObjectId| objects.iter().find(|o| o.id == *id);
        stream.snapshot(0, &objects, &covers, &lookup).unwrap();
        assert_eq!(reconcile(&mut stream, &scope, 1), Vec::new());
    }

    policy.apply(&GrantChange::Revoke {
        reader: READER,
        collection: NOTES,
        operation: Operation::ReadEvents,
    });
    let revoked_scope = PolicyScope::new(&policy, READER, collection_of);
    let exits = reconcile(&mut stream, &revoked_scope, 2);
    let kinds: Vec<UpdateKind> = exits.into_iter().map(|u| u.kind).collect();
    assert_eq!(
        kinds,
        vec![
            UpdateKind::ScopeExit([10; 32]),
            UpdateKind::ScopeExit([11; 32]),
            UpdateKind::ScopeExit([12; 32]),
        ]
    );
    assert_eq!(stream.held().count(), 0);
    // Repeated reconcile after exits emits nothing further.
    assert_eq!(reconcile(&mut stream, &revoked_scope, 3), Vec::new());
}

#[test]
fn partial_collection_revocation_exits_only_revoked_collection_objects() {
    let objects = vec![make_object(10, Vec::new()), make_object(20, Vec::new())];
    let collections = BTreeMap::from([([10; 32], NOTES), ([20; 32], MAIL)]);
    let collection_of = |id: &ObjectId| collections.get(id).copied();

    let mut policy = ReaderPolicy::from_log(&[
        GrantChange::Register(NOTES),
        GrantChange::Register(MAIL),
        GrantChange::Grant {
            reader: READER,
            collection: NOTES,
            operation: Operation::ReadEvents,
        },
        GrantChange::Grant {
            reader: READER,
            collection: MAIL,
            operation: Operation::ReadEvents,
        },
    ]);
    let mut stream = make_stream();
    {
        let scope = PolicyScope::new(&policy, READER, collection_of);
        let covers = |id: &ObjectId| scope.covers(id);
        let lookup = |id: &ObjectId| objects.iter().find(|o| o.id == *id);
        stream.snapshot(0, &objects, &covers, &lookup).unwrap();
    }

    policy.apply(&GrantChange::Revoke {
        reader: READER,
        collection: NOTES,
        operation: Operation::ReadEvents,
    });
    let scope = PolicyScope::new(&policy, READER, collection_of);
    let exits = reconcile(&mut stream, &scope, 5);
    assert_eq!(exits.len(), 1);
    assert_eq!(exits[0].kind, UpdateKind::ScopeExit([10; 32]));
    assert_eq!(stream.held().copied().collect::<Vec<_>>(), vec![[20; 32]]);
}

#[test]
fn revoked_scope_suppresses_subsequent_upserts() {
    let objects = vec![make_object(10, Vec::new())];
    let collections = BTreeMap::from([([10; 32], NOTES)]);
    let collection_of = |id: &ObjectId| collections.get(id).copied();

    let mut policy = ReaderPolicy::from_log(&[
        GrantChange::Register(NOTES),
        GrantChange::Grant {
            reader: READER,
            collection: NOTES,
            operation: Operation::ReadEvents,
        },
    ]);
    let mut stream = make_stream();
    {
        let scope = PolicyScope::new(&policy, READER, collection_of);
        let covers = |id: &ObjectId| scope.covers(id);
        let lookup = |id: &ObjectId| objects.iter().find(|o| o.id == *id);
        stream.snapshot(0, &objects, &covers, &lookup).unwrap();
    }

    policy.apply(&GrantChange::Revoke {
        reader: READER,
        collection: NOTES,
        operation: Operation::ReadEvents,
    });
    let scope = PolicyScope::new(&policy, READER, collection_of);
    let _ = reconcile(&mut stream, &scope, 10);
    let covers = |id: &ObjectId| scope.covers(id);
    assert_eq!(stream.emit(Change::Upsert(&objects[0]), 11, &covers), None);
}

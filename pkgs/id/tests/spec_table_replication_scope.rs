#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Spec-derived test tables for `id_core::replication_scope`.
//!
//! Covers `PolicyScope::covers` across registered/unregistered/unmapped
//! objects, fresh vs offline policies, and `reconcile` scope-exit emission
//! after policy revocation.

use id_core::id_shape::{ContentId, HashProfile};
use id_core::partial_replication::{
    Change, Grant, IssuerStream, Lifetime, ObjectId, Operations, PlaceholderKey, SourceObject,
    UpdateKind,
};
use id_core::reader_policy::{CollectionId, GrantChange, Operation, ReaderId, ReaderPolicy};
use id_core::replication_scope::{PolicyScope, reconcile};
use std::collections::BTreeMap;

const READER: ReaderId = [7; 32];
const COL_A: CollectionId = [1; 32];
const COL_B: CollectionId = [2; 32];

fn make_object(id_byte: u8) -> SourceObject {
    SourceObject {
        id: [id_byte; 32],
        content: ContentId::new(HashProfile::RawBlake3_256, [id_byte; 32]),
        refs: Vec::new(),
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
fn policy_scope_covers_matrix() {
    let collections = BTreeMap::from([([10; 32], COL_A), ([20; 32], COL_B)]);
    let collection_of = |id: &ObjectId| collections.get(id).copied();

    // Only COL_A is registered and granted ReadEvents; COL_B is registered with ReadIndex only.
    let mut policy = ReaderPolicy::from_log(&[
        GrantChange::Register(COL_A),
        GrantChange::Register(COL_B),
        GrantChange::Grant {
            reader: READER,
            collection: COL_A,
            operation: Operation::ReadEvents,
        },
        GrantChange::Grant {
            reader: READER,
            collection: COL_B,
            operation: Operation::ReadIndex,
        },
    ]);

    let scope = PolicyScope::new(&policy, READER, collection_of);
    assert!(scope.covers(&[10; 32]));
    assert!(!scope.covers(&[20; 32]));
    assert!(!scope.covers(&[99; 32]));

    // Offline policy never covers objects for new delivery.
    policy.set_offline(true);
    let offline_scope = PolicyScope::new(&policy, READER, collection_of);
    assert!(!offline_scope.covers(&[10; 32]));
}

#[test]
fn reconcile_emits_scope_exits_in_object_order_on_revocation() {
    let objects = vec![make_object(10), make_object(11), make_object(20)];
    let collections = BTreeMap::from([([10; 32], COL_A), ([11; 32], COL_A), ([20; 32], COL_B)]);
    let collection_of = |id: &ObjectId| collections.get(id).copied();

    let mut policy = ReaderPolicy::from_log(&[
        GrantChange::Register(COL_A),
        GrantChange::Register(COL_B),
        GrantChange::Grant {
            reader: READER,
            collection: COL_A,
            operation: Operation::ReadEvents,
        },
    ]);

    let mut stream = make_stream();
    {
        let scope = PolicyScope::new(&policy, READER, collection_of);
        let covers = |id: &ObjectId| scope.covers(id);
        let lookup = |id: &ObjectId| objects.iter().find(|o| o.id == *id);
        let snap = stream.snapshot(0, &objects, &covers, &lookup).unwrap();
        assert_eq!(snap.objects.len(), 2);
        assert!(reconcile(&mut stream, &scope, 1).is_empty());
    }

    policy.apply(&GrantChange::Revoke {
        reader: READER,
        collection: COL_A,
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
        ]
    );
    assert_eq!(stream.held().count(), 0);

    let covers = |id: &ObjectId| revoked_scope.covers(id);
    assert_eq!(stream.emit(Change::Upsert(&objects[0]), 3, &covers), None);
}

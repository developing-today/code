//! Spec-derived table tests for `id_core::partial_replication`.
//!
//! Covers `Grant::new` / `is_live` / `revoke`, `PlaceholderKey::derive` / `token`,
//! `cut_snapshot`, `Snapshot::chunks` + `ChunkReceiver`, and `Replica::load`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::id_shape::{ContentId, HashProfile};
use id_core::partial_replication::{
    ChunkReceiver, DeliveredRef, Grant, Lifetime, MAX_REFS_PER_OBJECT, MAX_SLICE_OBJECTS, ObjectId,
    Operations, PlaceholderKey, Reference, Replica, ReplicationError, SourceObject, cut_snapshot,
};

fn oid(n: u8) -> ObjectId {
    [n; 32]
}

fn source_obj(n: u8, refs: &[(u8, bool)]) -> SourceObject {
    SourceObject {
        id: oid(n),
        content: ContentId::of_bytes(HashProfile::RawBlake3_256, &[n]).expect("content id"),
        refs: refs
            .iter()
            .map(|&(target, optional)| Reference {
                field: format!("ref_{target}"),
                target: oid(target),
                optional,
            })
            .collect(),
    }
}

#[test]
fn grant_validation_and_lifetime_table() {
    assert_eq!(MAX_SLICE_OBJECTS, 1 << 20);
    assert_eq!(MAX_REFS_PER_OBJECT, 1024);

    // Grant without read is refused.
    let no_read = Operations {
        read: false,
        subscribe: false,
        write: true,
        append: false,
    };
    assert!(matches!(
        Grant::new([1u8; 32], no_read, Lifetime::Standing, false),
        Err(ReplicationError::InvalidGrant(_))
    ));

    // SnapshotOnce cannot subscribe.
    let sub_ops = Operations {
        read: true,
        subscribe: true,
        write: false,
        append: false,
    };
    assert!(matches!(
        Grant::new([2u8; 32], sub_ops, Lifetime::SnapshotOnce, false),
        Err(ReplicationError::InvalidGrant(_))
    ));

    // ExpiresAt liveness boundary and revocation.
    let mut timed =
        Grant::new([3u8; 32], sub_ops, Lifetime::ExpiresAt(500), false).expect("valid timed grant");
    assert!(timed.is_live(0));
    assert!(timed.is_live(499));
    assert!(!timed.is_live(500));

    let mut standing =
        Grant::new([4u8; 32], sub_ops, Lifetime::Standing, false).expect("standing grant");
    assert!(standing.is_live(1_000_000));
    standing.revoke();
    assert!(!standing.is_live(0));
    timed.revoke();
    assert!(!timed.is_live(0));
}

#[test]
fn placeholder_key_tokens_are_deterministic_and_grant_scoped() {
    let secret = [42u8; 32];
    let k1 = PlaceholderKey::derive(&secret, &[1u8; 32]);
    let k1_again = PlaceholderKey::derive(&secret, &[1u8; 32]);
    let k2 = PlaceholderKey::derive(&secret, &[2u8; 32]);

    assert_eq!(k1.token(&oid(9)), k1_again.token(&oid(9)));
    assert_ne!(k1.token(&oid(9)), k2.token(&oid(9)));
    assert_ne!(k1.token(&oid(9)), k1.token(&oid(10)));
}

#[test]
fn cut_snapshot_chunk_reassembly_and_replica_load() {
    let ops = Operations {
        read: true,
        subscribe: true,
        write: false,
        append: false,
    };
    let grant = Grant::new([7u8; 32], ops, Lifetime::Standing, false).expect("grant");
    let key = PlaceholderKey::derive(&[99u8; 32], grant.id());

    // Objects 1, 2 are covered; 5 is outside the grant.
    let objs = vec![
        source_obj(1, &[(2, false), (5, false)]),
        source_obj(2, &[]),
        source_obj(5, &[]),
    ];
    let covers = |id: &ObjectId| id[0] <= 2;
    let lookup = |id: &ObjectId| objs.iter().find(|o| o.id == *id);

    let snap = cut_snapshot(&grant, 1, 10, &key, &objs, &covers, &lookup).expect("cut snapshot");
    assert_eq!(snap.epoch, 1);
    assert_eq!(snap.objects.len(), 2);
    assert_eq!(snap.manifest().len(), 2);

    // Object 1 has one Direct ref (2) and one Placeholder ref (5).
    let obj1 = snap
        .objects
        .iter()
        .find(|o| o.id == oid(1))
        .expect("object 1 in snapshot");
    assert!(matches!(obj1.refs[0], DeliveredRef::Direct { .. }));
    assert!(matches!(obj1.refs[1], DeliveredRef::Placeholder { .. }));

    // Reassemble via ChunkReceiver.
    let chunks = snap.chunks(1);
    assert_eq!(chunks.len(), 2);
    let mut rx = ChunkReceiver::new(*grant.id(), snap.epoch);
    for chunk in chunks {
        rx.accept(chunk).expect("accept chunk");
    }
    let reassembled = rx.finish().expect("complete snapshot");
    assert_eq!(reassembled, snap);

    let replica = Replica::load(reassembled, 10);
    assert_eq!(replica.epoch(), 1);
    assert_eq!(replica.objects().len(), 2);
    assert!(!replica.needs_resync());
    assert!(!replica.paused());
}

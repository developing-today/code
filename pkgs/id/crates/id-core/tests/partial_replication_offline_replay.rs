//! Defensive offline-replay verification tests for `id_core::partial_replication`.
//!
//! Threat model (Refs #5800):
//! - Replaying a `SnapshotOnce` grant must refuse a second cut (`AlreadyCut`),
//!   and revoked or expired grants must refuse resync and emit zero updates.
//! - Placeholder tokens must be deterministic within one grant yet unlinkable
//!   across distinct grants, and optional references to withheld targets must
//!   be omitted rather than leaked.
//! - `Replica::apply` must reject foreign grants (`Mismatch`), treat replayed
//!   epochs (`<= replica.epoch`) as idempotent `Duplicate`, latch `NeedsResync`
//!   on epoch gaps, and enforce object caps by pausing cleanly.
//! - `ChunkReceiver` must acknowledge replayed chunks idempotently while
//!   rejecting foreign-grant, foreign-epoch, or out-of-order future chunks.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::content_id::raw_content_id;
use id_core::partial_replication::{
    Applied, Change, ChunkReceiver, DeliveredRef, Grant, GrantId, IssuerStream, Lifetime, ObjectId,
    Operations, PlaceholderKey, Reference, Replica, ReplicationError, SourceObject, Update,
    UpdateKind,
};

const ISSUER_SECRET: [u8; 32] = [0x42; 32];
const GRANT_A: GrantId = [0x11; 32];
const GRANT_B: GrantId = [0x22; 32];

fn oid(n: u8) -> ObjectId {
    [n; 32]
}

fn source_obj(id: u8, payload: &[u8], refs: Vec<Reference>) -> SourceObject {
    SourceObject {
        id: oid(id),
        content: raw_content_id(payload),
        refs,
    }
}

fn read_sub_ops() -> Operations {
    Operations {
        read: true,
        subscribe: true,
        write: false,
        append: false,
    }
}

#[test]
fn grant_validation_and_snapshot_once_refuses_second_cut() {
    let no_read = Operations::default();
    assert!(matches!(
        Grant::new(GRANT_A, no_read, Lifetime::Standing, false),
        Err(ReplicationError::InvalidGrant(_))
    ));
    assert!(matches!(
        Grant::new(GRANT_A, read_sub_ops(), Lifetime::SnapshotOnce, false),
        Err(ReplicationError::InvalidGrant(_))
    ));

    let read_only = Operations {
        read: true,
        ..Operations::default()
    };
    let grant = Grant::new(GRANT_A, read_only, Lifetime::SnapshotOnce, false).unwrap();
    let key = PlaceholderKey::derive(&ISSUER_SECRET, &GRANT_A);
    let mut stream = IssuerStream::new(grant, key);

    let o1 = source_obj(1, b"v1", vec![]);
    let all = [o1.clone()];
    let snap = stream
        .snapshot(100, all.iter(), &|_| true, &|_| None)
        .unwrap();
    assert_eq!(snap.objects.len(), 1);

    // Replaying snapshot cut on a SnapshotOnce grant must fail with AlreadyCut.
    assert_eq!(
        stream.snapshot(101, all.iter(), &|_| true, &|_| None),
        Err(ReplicationError::AlreadyCut)
    );
}

#[test]
fn revoked_and_expired_grants_emit_nothing_and_refuse_resync() {
    let grant = Grant::new(GRANT_A, read_sub_ops(), Lifetime::ExpiresAt(500), false).unwrap();
    let key = PlaceholderKey::derive(&ISSUER_SECRET, &GRANT_A);
    let mut stream = IssuerStream::new(grant, key);

    let o1 = source_obj(1, b"init", vec![]);
    let o2 = source_obj(2, b"later", vec![]);
    let all = [o1.clone()];
    assert!(
        stream
            .snapshot(100, all.iter(), &|_| true, &|_| None)
            .is_ok()
    );

    // At exact expiry timestamp (`now == 500`), grant is no longer live.
    assert!(!stream.grant().is_live(500));
    assert!(stream.emit(Change::Upsert(&o2), 500, &|_| true).is_none());
    assert!(stream.recheck(&oid(1), 500, &|_| false).is_none());
    assert_eq!(
        stream.snapshot(500, all.iter(), &|_| true, &|_| None),
        Err(ReplicationError::GrantEnded)
    );

    // Standing grant revoked mid-stream emits nothing and refuses resync.
    let standing = Grant::new(GRANT_B, read_sub_ops(), Lifetime::Standing, false).unwrap();
    let mut stream2 = IssuerStream::new(standing, PlaceholderKey::derive(&ISSUER_SECRET, &GRANT_B));
    assert!(
        stream2
            .snapshot(10, all.iter(), &|_| true, &|_| None)
            .is_ok()
    );
    stream2.grant_mut().revoke();
    assert!(!stream2.grant().is_live(11));
    assert!(stream2.emit(Change::Upsert(&o2), 11, &|_| true).is_none());
    assert_eq!(
        stream2.snapshot(11, all.iter(), &|_| true, &|_| None),
        Err(ReplicationError::GrantEnded)
    );
}

#[test]
fn placeholder_tokens_match_within_grant_and_unlink_across_grants() {
    let key_a = PlaceholderKey::derive(&ISSUER_SECRET, &GRANT_A);
    let key_b = PlaceholderKey::derive(&ISSUER_SECRET, &GRANT_B);
    let hidden_target = oid(99);

    assert_eq!(key_a.token(&hidden_target), key_a.token(&hidden_target));
    assert_ne!(key_a.token(&hidden_target), key_b.token(&hidden_target));

    let obj = source_obj(
        1,
        b"holder",
        vec![
            Reference {
                field: "required_hidden".to_owned(),
                target: hidden_target,
                optional: false,
            },
            Reference {
                field: "optional_hidden".to_owned(),
                target: hidden_target,
                optional: true,
            },
        ],
    );
    let grant = Grant::new(GRANT_A, read_sub_ops(), Lifetime::Standing, false).unwrap();
    let mut stream = IssuerStream::new(grant, key_a.clone());
    let snap = stream
        .snapshot(0, [obj].iter(), &|id| *id == oid(1), &|_| None)
        .unwrap();

    assert_eq!(snap.objects.len(), 1);
    assert_eq!(
        snap.objects[0].refs,
        vec![DeliveredRef::Placeholder {
            field: "required_hidden".to_owned(),
            token: key_a.token(&hidden_target),
        }]
    );
}

#[test]
fn replica_rejects_foreign_grant_deduplicates_replayed_epochs_and_flags_gaps() {
    let grant = Grant::new(GRANT_A, read_sub_ops(), Lifetime::Standing, false).unwrap();
    let key = PlaceholderKey::derive(&ISSUER_SECRET, &GRANT_A);
    let mut stream = IssuerStream::new(grant, key);

    let o1 = source_obj(1, b"one", vec![]);
    let o2 = source_obj(2, b"two", vec![]);
    let o3 = source_obj(3, b"three", vec![]);
    let snap = stream
        .snapshot(1, [o1].iter(), &|_| true, &|_| None)
        .unwrap();
    let mut replica = Replica::load(snap, 10);
    assert_eq!(replica.epoch(), 0);

    let u1 = stream.emit(Change::Upsert(&o2), 2, &|_| true).unwrap();
    let u2 = stream.emit(Change::Upsert(&o3), 3, &|_| true).unwrap();
    assert_eq!(u1.epoch, 1);
    assert_eq!(u2.epoch, 2);

    // Foreign grant update must fail with Mismatch.
    let mut foreign = u1.clone();
    foreign.grant = GRANT_B;
    assert_eq!(replica.apply(foreign), Err(ReplicationError::Mismatch));

    // Normal apply advances epoch to 1; replaying u1 returns Duplicate.
    assert_eq!(replica.apply(u1.clone()), Ok(Applied::Applied));
    assert_eq!(replica.epoch(), 1);
    assert_eq!(replica.apply(u1), Ok(Applied::Duplicate));
    assert_eq!(replica.epoch(), 1);

    // Skipping epoch 2 (sending epoch 3) latches NeedsResync.
    let skipped = Update {
        grant: GRANT_A,
        epoch: 3,
        kind: UpdateKind::Tombstone(oid(2)),
    };
    assert_eq!(replica.apply(skipped), Ok(Applied::NeedsResync));
    assert!(replica.needs_resync());
    // Even if epoch 2 arrives later, NeedsResync stays latched until fresh snapshot.
    assert_eq!(replica.apply(u2), Ok(Applied::NeedsResync));
}

#[test]
fn replica_cap_pauses_without_dropping_state_and_unpauses_on_set_cap() {
    let grant = Grant::new(GRANT_A, read_sub_ops(), Lifetime::Standing, false).unwrap();
    let key = PlaceholderKey::derive(&ISSUER_SECRET, &GRANT_A);
    let mut stream = IssuerStream::new(grant, key);

    let o1 = source_obj(1, b"one", vec![]);
    let o2 = source_obj(2, b"two", vec![]);
    let snap = stream
        .snapshot(1, [o1].iter(), &|_| true, &|_| None)
        .unwrap();
    let mut replica = Replica::load(snap, 1);
    assert!(!replica.paused());
    assert_eq!(replica.objects().len(), 1);

    let u1 = stream.emit(Change::Upsert(&o2), 2, &|_| true).unwrap();
    assert_eq!(replica.apply(u1.clone()), Ok(Applied::Paused));
    assert!(replica.paused());
    assert_eq!(replica.epoch(), 0);
    assert_eq!(replica.objects().len(), 1);

    replica.set_cap(2);
    assert!(!replica.paused());
    assert_eq!(replica.apply(u1), Ok(Applied::Applied));
    assert_eq!(replica.epoch(), 1);
    assert_eq!(replica.objects().len(), 2);
}

#[test]
fn chunk_receiver_resumes_idempotently_and_rejects_foreign_or_future_chunks() {
    let grant = Grant::new(GRANT_A, read_sub_ops(), Lifetime::Standing, false).unwrap();
    let key = PlaceholderKey::derive(&ISSUER_SECRET, &GRANT_A);
    let mut stream = IssuerStream::new(grant, key);

    let objs = [
        source_obj(1, b"a", vec![]),
        source_obj(2, b"b", vec![]),
        source_obj(3, b"c", vec![]),
    ];
    let snap = stream
        .snapshot(1, objs.iter(), &|_| true, &|_| None)
        .unwrap();
    let chunks = snap.chunks(1);
    assert_eq!(chunks.len(), 3);

    let mut rx = ChunkReceiver::new(GRANT_A, snap.epoch);
    // Out-of-order future chunk (index 1 before 0) fails with Mismatch.
    assert_eq!(
        rx.accept(chunks[1].clone()),
        Err(ReplicationError::Mismatch)
    );

    // Foreign grant chunk fails with Mismatch.
    let mut foreign_chunk = chunks[0].clone();
    foreign_chunk.grant = GRANT_B;
    assert_eq!(rx.accept(foreign_chunk), Err(ReplicationError::Mismatch));

    // Foreign epoch chunk fails with Mismatch.
    let mut wrong_epoch = chunks[0].clone();
    wrong_epoch.epoch = snap.epoch + 1;
    assert_eq!(rx.accept(wrong_epoch), Err(ReplicationError::Mismatch));

    // Accept chunk 0, then replay chunk 0 idempotently.
    assert_eq!(rx.accept(chunks[0].clone()), Ok((GRANT_A, snap.epoch, 0)));
    assert_eq!(rx.next(), 1);
    assert_eq!(rx.accept(chunks[0].clone()), Ok((GRANT_A, snap.epoch, 0)));
    assert_eq!(rx.next(), 1);

    // Finish remaining chunks.
    assert_eq!(rx.accept(chunks[1].clone()), Ok((GRANT_A, snap.epoch, 1)));
    assert_eq!(rx.accept(chunks[2].clone()), Ok((GRANT_A, snap.epoch, 2)));
    let rebuilt = rx.finish().unwrap();
    assert_eq!(rebuilt, snap);
}

#[test]
fn unheld_object_changes_emit_nothing_preserving_existence_privacy() {
    let grant = Grant::new(GRANT_A, read_sub_ops(), Lifetime::Standing, false).unwrap();
    let key = PlaceholderKey::derive(&ISSUER_SECRET, &GRANT_A);
    let mut stream = IssuerStream::new(grant, key);

    let held = source_obj(1, b"held", vec![]);
    let secret = source_obj(2, b"secret", vec![]);
    let _snap = stream
        .snapshot(1, [held].iter(), &|id| *id == oid(1), &|_| None)
        .unwrap();

    // Upsert/delete/recheck on unheld, uncovered objects emit nothing and do not advance epoch.
    assert!(
        stream
            .emit(Change::Upsert(&secret), 2, &|id| *id == oid(1))
            .is_none()
    );
    assert!(
        stream
            .emit(Change::Delete(oid(2)), 3, &|id| *id == oid(1))
            .is_none()
    );
    assert!(stream.recheck(&oid(2), 4, &|id| *id == oid(1)).is_none());
    assert_eq!(stream.epoch(), 0);

    // Held object leaving scope emits reason-free ScopeExit.
    let exit = stream.recheck(&oid(1), 5, &|_| false).unwrap();
    assert_eq!(exit.epoch, 1);
    assert_eq!(exit.kind, UpdateKind::ScopeExit(oid(1)));
}

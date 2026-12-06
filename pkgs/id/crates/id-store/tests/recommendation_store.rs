//! Persisted recommendation snapshots (slice C9140-02, issue #10189;
//! parent #9140).
//!
//! Oracle: **model** — the store keeps parent and page envelopes
//! distinct and immutable, never lets a page `EnvelopeId` stand in for
//! the parent `SnapshotId`, binds every cursor to its parent plus
//! position, re-verifies every record it reads, and keeps every
//! snapshot that a legal hold or a recorded comparison requires, across
//! reopen, retry and partial failure.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use ed25519_dalek::SigningKey;

use id_store::recommendation_object::{
    Candidate, Cursor, HistoryRecord, ParentSpec, RecommendationError, RecommendationSnapshot,
    RetentionClass, RetentionPolicy, SnapshotId,
};
use id_store::recommendation_store::{
    IdempotencyKey, MemoryBackend, Principal, RecommendationStore, RecordBackend, StoreError,
};

fn candidate(id: &str, score_micros: u64, arrival_sequence: u64) -> Candidate {
    Candidate {
        id: id.to_owned(),
        score_micros,
        arrival_sequence,
    }
}

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn spec(tenant: &str, created_at: u64, retention: RetentionClass) -> ParentSpec {
    ParentSpec {
        tenant: tenant.to_owned(),
        subject: "user-1".to_owned(),
        input_ref: "history:q-1".to_owned(),
        algorithm: "score-desc-id-asc-v1".to_owned(),
        model_version: "ranker-3".to_owned(),
        created_at,
        cutoff_sequence: 7,
        page_size: 2,
        candidates: vec![
            candidate("rec-b", 900, 5),
            candidate("rec-c", 700, 7),
            candidate("rec-a", 900, 4),
            candidate("rec-aa", 999, 8),
        ],
        provenance: "ranker@node-1".to_owned(),
        retention,
    }
}

/// A later run over more arrivals with a new model: `rec-aa` enters at
/// the top and `rec-c` rises above `rec-a` and `rec-b`.
fn later_spec(tenant: &str, created_at: u64) -> ParentSpec {
    let mut later = spec(tenant, created_at, RetentionClass::Comparison);
    later.model_version = "ranker-4".to_owned();
    later.cutoff_sequence = 8;
    later.candidates[1] = candidate("rec-c", 950, 7);
    later
}

const fn policy() -> RetentionPolicy {
    RetentionPolicy {
        hot_intermediate_ttl: 60,
        comparison_ttl: 3_600,
        history_ttl: 600,
    }
}

fn user(tenant: &str) -> Principal {
    Principal {
        tenant: tenant.to_owned(),
        id: "user-1".to_owned(),
        admin: false,
    }
}

fn admin(tenant: &str) -> Principal {
    Principal {
        tenant: tenant.to_owned(),
        id: "admin-1".to_owned(),
        admin: true,
    }
}

fn idem(value: &str) -> IdempotencyKey {
    IdempotencyKey(value.to_owned())
}

fn store() -> RecommendationStore<MemoryBackend> {
    RecommendationStore::open(MemoryBackend::new(), policy())
}

fn sign(spec: ParentSpec) -> RecommendationSnapshot {
    RecommendationSnapshot::sign(spec, "ranker", &key(1)).unwrap()
}

/// Admits `parent` and every one of its pages; returns its ID.
fn admit_all(
    store: &mut RecommendationStore<MemoryBackend>,
    principal: &Principal,
    parent: &RecommendationSnapshot,
) -> SnapshotId {
    let id = store
        .admit_parent(principal, parent.envelope.clone())
        .unwrap();
    let mut cursor = Some(parent.first_cursor());
    while let Some(next) = cursor {
        let page = parent.sign_page(next, "ranker", &key(1)).unwrap();
        store.admit_page(principal, page.envelope.clone()).unwrap();
        cursor = page.next_cursor();
    }
    id
}

fn ids(candidates: &[Candidate]) -> Vec<&str> {
    candidates.iter().map(|item| item.id.as_str()).collect()
}

fn snapshot_record_key(backend: &MemoryBackend) -> String {
    backend
        .keys()
        .into_iter()
        .find(|key| key.contains("/s/"))
        .unwrap()
}

fn bytes_at(backend: &MemoryBackend, key: &str) -> Vec<u8> {
    backend.get(key).unwrap().unwrap().bytes
}

/// Oracle: a rejected release leaves retention protection and the CAS generation intact.
#[test]
fn failed_legal_hold_release_preserves_protection_across_reopen() {
    let mut store = RecommendationStore::open(MemoryBackend::with_max_records(3), policy());
    let principal = admin("tenant-a");
    let parent = sign(spec("tenant-a", 100, RetentionClass::HotIntermediate));
    store.admit_parent(&principal, parent.envelope.clone()).unwrap();
    let generation = store.set_legal_hold(&principal, &idem("hold"), &parent.id, true, None).unwrap();
    let held = store.legal_hold(&principal, &parent.id).unwrap();
    assert_eq!(store.set_legal_hold(&principal, &idem("release"), &parent.id, false, Some(generation)), Err(StoreError::QuotaExceeded));
    let mut store = RecommendationStore::open(store.into_backend(), policy());
    assert_eq!(store.legal_hold(&principal, &parent.id).unwrap(), held);
    assert_eq!(store.set_legal_hold(&principal, &idem("release"), &parent.id, false, Some(generation)), Err(StoreError::QuotaExceeded));
    store.sweep(161).unwrap();
    assert!(store.snapshot(&principal, &parent.id).is_ok());
}

#[test]
fn parent_and_pages_persist_as_distinct_immutable_records() {
    let mut store = store();
    let principal = user("tenant-a");
    let parent = sign(spec("tenant-a", 100, RetentionClass::HotIntermediate));
    let id = store
        .admit_parent(&principal, parent.envelope.clone())
        .unwrap();
    assert_eq!(id, parent.id);

    // A boundary whose page is not stored yet reads as absent.
    assert_eq!(store.page(&principal, parent.first_cursor()).unwrap(), None);

    let first = parent
        .sign_page(parent.first_cursor(), "ranker", &key(1))
        .unwrap();
    let first_id = store
        .admit_page(&principal, first.envelope.clone())
        .unwrap();
    assert_ne!(
        first_id, id,
        "a page EnvelopeId never stands for the parent"
    );
    let second = parent
        .sign_page(first.next_cursor().unwrap(), "ranker", &key(1))
        .unwrap();
    store
        .admit_page(&principal, second.envelope.clone())
        .unwrap();
    assert_eq!(second.next_cursor(), None);

    // Admitting pages leaves the parent and its ID unchanged.
    let stored = store.snapshot(&principal, &id).unwrap();
    assert_eq!(stored.id, id);
    assert_eq!(stored.envelope, parent.envelope);

    let read = store
        .page(&principal, parent.first_cursor())
        .unwrap()
        .unwrap();
    assert_eq!(read.envelope_id, first_id);
    assert_eq!(read.parent, id);
    assert_eq!(ids(&read.content.entries), ["rec-a", "rec-b"]);
    let pages = store.pages(&principal, &id).unwrap();
    assert_eq!(pages.len(), 2);
    assert_eq!(ids(&pages[1].content.entries), ["rec-c"]);
    assert!(pages[1].content.done);

    // The same envelopes again are no-ops; another valid envelope for a
    // stored position is a conflict.
    assert_eq!(
        store
            .admit_parent(&principal, parent.envelope.clone())
            .unwrap(),
        id
    );
    assert_eq!(
        store
            .admit_page(&principal, first.envelope.clone())
            .unwrap(),
        first_id
    );
    let rival = parent
        .sign_page(parent.first_cursor(), "ranker-2", &key(2))
        .unwrap();
    assert_eq!(
        store.admit_page(&principal, rival.envelope),
        Err(StoreError::Conflict)
    );
    assert_eq!(store.backend().len(), 3);
}

#[test]
fn cursors_bind_parent_and_position() {
    let mut store = store();
    let principal = user("tenant-a");
    let parent = sign(spec("tenant-a", 100, RetentionClass::HotIntermediate));
    let other = sign(later_spec("tenant-a", 200));
    let id = admit_all(&mut store, &principal, &parent);

    assert_eq!(
        store.page(
            &principal,
            Cursor {
                parent: id,
                position: 1,
            },
        ),
        Err(StoreError::Rejected(
            RecommendationError::InvalidPagePosition
        ))
    );
    // A cursor naming a parent that is not stored is refused, never
    // answered from another parent's pages.
    assert_eq!(
        store.page(&principal, other.first_cursor()),
        Err(StoreError::Rejected(
            RecommendationError::WrongParentSnapshotId
        ))
    );
    // A page of an unstored parent cannot be admitted.
    let orphan = other
        .sign_page(other.first_cursor(), "ranker", &key(1))
        .unwrap();
    assert_eq!(
        store.admit_page(&principal, orphan.envelope),
        Err(StoreError::NotFound)
    );
}

#[test]
fn reopen_reads_back_the_same_snapshot_and_pages() {
    let mut store = store();
    let principal = user("tenant-a");
    let parent = sign(spec("tenant-a", 100, RetentionClass::HotIntermediate));
    let id = admit_all(&mut store, &principal, &parent);
    let before = store.pages(&principal, &id).unwrap();

    let reopened = RecommendationStore::open(store.into_backend(), policy());
    assert_eq!(reopened.snapshot(&principal, &id).unwrap().id, id);
    assert_eq!(reopened.pages(&principal, &id).unwrap(), before);
}

#[test]
fn tenants_are_isolated_and_principals_checked() {
    let mut store = store();
    let parent = sign(spec("tenant-a", 100, RetentionClass::HotIntermediate));
    let id = admit_all(&mut store, &user("tenant-a"), &parent);

    assert_eq!(
        store.snapshot(&user("tenant-b"), &id),
        Err(StoreError::NotFound)
    );
    assert_eq!(
        store.page(&user("tenant-b"), parent.first_cursor()),
        Err(StoreError::Rejected(
            RecommendationError::WrongParentSnapshotId
        ))
    );
    assert_eq!(
        store.admit_parent(&user("tenant-b"), parent.envelope.clone()),
        Err(StoreError::Unauthorized)
    );
    let nobody = Principal {
        tenant: "tenant-a".to_owned(),
        id: String::new(),
        admin: true,
    };
    assert_eq!(store.snapshot(&nobody, &id), Err(StoreError::Unauthorized));
    // Admin operations need an admin.
    assert_eq!(
        store.legal_hold(&user("tenant-a"), &id),
        Err(StoreError::Unauthorized)
    );
    assert_eq!(
        store.delete(&user("tenant-a"), &idem("d-1"), &id),
        Err(StoreError::Unauthorized)
    );
}

#[test]
fn corrupt_or_misplaced_records_are_reported_not_served() {
    let mut store = store();
    let principal = user("tenant-a");
    let parent = sign(spec("tenant-a", 100, RetentionClass::HotIntermediate));
    let other = sign(later_spec("tenant-a", 200));
    let id = admit_all(&mut store, &principal, &parent);
    let other_id = store
        .admit_parent(&principal, other.envelope.clone())
        .unwrap();

    // A page record moved to another position fails its key check.
    let page_keys: Vec<String> = store
        .backend()
        .keys()
        .into_iter()
        .filter(|key| key.contains("/p/"))
        .collect();
    assert_eq!(page_keys.len(), 2);
    let mut moved = store.backend().clone();
    let last_page = bytes_at(&moved, &page_keys[1]);
    moved.overwrite(&page_keys[0], last_page);
    let moved = RecommendationStore::open(moved, policy());
    assert!(matches!(
        moved.pages(&principal, &id),
        Err(StoreError::Corrupt(_))
    ));

    // One parent's record stored under another's key fails its key check.
    let mut swapped = store.backend().clone();
    let keys: Vec<String> = swapped
        .keys()
        .into_iter()
        .filter(|key| key.contains("/s/"))
        .collect();
    assert_eq!(keys.len(), 2);
    let first = bytes_at(&swapped, &keys[0]);
    swapped.overwrite(&keys[1], first);
    let swapped = RecommendationStore::open(swapped, policy());
    let one = swapped.snapshot(&principal, &id);
    let two = swapped.snapshot(&principal, &other_id);
    assert!(
        matches!(one, Err(StoreError::Corrupt(_))) || matches!(two, Err(StoreError::Corrupt(_)))
    );

    // Garbage bytes are corrupt, and sweeping does not remove them.
    let snapshot_key = snapshot_record_key(store.backend());
    store
        .backend_mut()
        .overwrite(&snapshot_key, vec![0xff, 0x00]);
    let broken = store
        .snapshot(&principal, &id)
        .err()
        .or_else(|| store.snapshot(&principal, &other_id).err());
    assert!(matches!(broken, Some(StoreError::Corrupt(_))));
    let count = store.backend().len();
    assert!(matches!(
        store.sweep(1_000_000),
        Err(StoreError::Corrupt(_))
    ));
    assert!(store.backend().len() <= count);
    assert!(store.backend().keys().contains(&snapshot_key));
}

#[test]
fn legal_hold_is_conditional_and_idempotent() {
    let mut store = store();
    let operator = admin("tenant-a");
    let parent = sign(spec("tenant-a", 100, RetentionClass::HotIntermediate));
    let id = admit_all(&mut store, &operator, &parent);

    let unheld = store.legal_hold(&operator, &id).unwrap();
    assert!(!unheld.held);
    assert_eq!(unheld.generation, None);
    let generation = store
        .set_legal_hold(&operator, &idem("hold-1"), &id, true, None)
        .unwrap();
    // A retry under the same key returns the first result.
    assert_eq!(
        store
            .set_legal_hold(&operator, &idem("hold-1"), &id, true, None)
            .unwrap(),
        generation
    );
    // The same key for a different request is a conflict.
    assert_eq!(
        store.set_legal_hold(&operator, &idem("hold-1"), &id, false, Some(generation)),
        Err(StoreError::Conflict)
    );
    // A new request from a stale read is refused.
    assert_eq!(
        store.set_legal_hold(&operator, &idem("hold-2"), &id, false, None),
        Err(StoreError::Stale)
    );
    let held = store.legal_hold(&operator, &id).unwrap();
    assert!(held.held);
    assert_eq!(held.generation, Some(generation));

    assert_eq!(
        store.delete(&operator, &idem("delete-1"), &id),
        Err(StoreError::Rejected(RecommendationError::LegalHold))
    );
    assert_eq!(store.sweep(1_000_000).unwrap().snapshots, Vec::new());
    assert!(store.snapshot(&operator, &id).is_ok());

    store
        .set_legal_hold(&operator, &idem("release-1"), &id, false, held.generation)
        .unwrap();
    assert_eq!(store.delete(&operator, &idem("delete-1"), &id).unwrap(), 2);
    // A retried delete returns its first result.
    assert_eq!(store.delete(&operator, &idem("delete-1"), &id).unwrap(), 2);
    assert_eq!(store.snapshot(&operator, &id), Err(StoreError::NotFound));
    assert_eq!(
        store.set_legal_hold(&operator, &idem(""), &id, true, None),
        Err(StoreError::Rejected(RecommendationError::Malformed(
            "idempotency key is empty"
        )))
    );
}

#[test]
fn admin_views_the_before_after_pair() {
    let mut store = store();
    let operator = admin("tenant-a");
    let before = sign(spec("tenant-a", 100, RetentionClass::Comparison));
    let after = sign(later_spec("tenant-a", 200));
    let before_id = admit_all(&mut store, &operator, &before);
    let after_id = admit_all(&mut store, &operator, &after);

    let comparison = store
        .compare(&operator, &idem("cmp-1"), &before_id, &after_id)
        .unwrap();
    assert_eq!(
        store
            .compare(&operator, &idem("cmp-1"), &before_id, &after_id)
            .unwrap(),
        comparison
    );
    assert_eq!(
        store.before_after(&user("tenant-a"), &comparison),
        Err(StoreError::Unauthorized)
    );
    assert_eq!(
        store.before_after(&admin("tenant-b"), &comparison),
        Err(StoreError::NotFound)
    );

    let view = store.before_after(&operator, &comparison).unwrap();
    assert_eq!(view.before.id, before_id);
    assert_eq!(view.before.model_version, "ranker-3");
    assert_eq!(view.before.cutoff_sequence, 7);
    assert_eq!(ids(&view.before.ranked), ["rec-a", "rec-b", "rec-c"]);
    assert!(view.before.complete);
    assert_eq!(view.after.id, after_id);
    assert_eq!(view.after.model_version, "ranker-4");
    assert_eq!(
        ids(&view.after.ranked),
        ["rec-aa", "rec-c", "rec-a", "rec-b"]
    );
    assert!(view.after.complete);
    let changes: Vec<(&str, Option<usize>, Option<usize>)> = view
        .changes
        .iter()
        .map(|change| (change.id.as_str(), change.before, change.after))
        .collect();
    assert_eq!(
        changes,
        [
            ("rec-a", Some(0), Some(2)),
            ("rec-aa", None, Some(0)),
            ("rec-b", Some(1), Some(3)),
            ("rec-c", Some(2), Some(1)),
        ]
    );

    // A compared snapshot cannot be deleted or swept until released.
    assert_eq!(
        store.delete(&operator, &idem("delete-1"), &before_id),
        Err(StoreError::Rejected(RecommendationError::Referenced))
    );
    assert!(store.sweep(1_000_000).unwrap().snapshots.is_empty());
    assert!(
        store
            .release_comparison(&operator, &idem("rel-1"), &comparison)
            .unwrap()
    );
    assert!(
        store
            .release_comparison(&operator, &idem("rel-1"), &comparison)
            .unwrap()
    );
    assert!(
        !store
            .release_comparison(&operator, &idem("rel-2"), &comparison)
            .unwrap()
    );
    assert_eq!(
        store.before_after(&operator, &comparison),
        Err(StoreError::NotFound)
    );
    let swept = store.sweep(1_000_000).unwrap();
    assert_eq!(swept.snapshots.len(), 2);
    assert_eq!(swept.pages, 4);
}

#[test]
fn sweep_honours_class_ttls_and_keeps_history_separate() {
    let mut store = store();
    let principal = user("tenant-a");
    let hot = sign(spec("tenant-a", 100, RetentionClass::HotIntermediate));
    let kept = sign(spec("tenant-b", 100, RetentionClass::Comparison));
    let hot_id = admit_all(&mut store, &principal, &hot);
    let kept_id = admit_all(&mut store, &user("tenant-b"), &kept);
    let history = HistoryRecord {
        tenant: "tenant-a".to_owned(),
        input_ref: "history:q-1".to_owned(),
        created_at: 100,
    };
    store.record_history(&principal, "q-1", &history).unwrap();
    assert_eq!(
        store.record_history(&user("tenant-b"), "q-1", &history),
        Err(StoreError::Unauthorized)
    );

    // Nothing has expired yet.
    let early = store.sweep(159).unwrap();
    assert!(early.snapshots.is_empty());
    assert_eq!(early.history, 0);

    // The hot snapshot expires; history and the comparison-class
    // snapshot remain.
    let hot_swept = store.sweep(160).unwrap();
    assert_eq!(hot_swept.snapshots, vec![hot_id]);
    assert_eq!(hot_swept.pages, 2);
    assert_eq!(hot_swept.history, 0);
    assert_eq!(store.history(&principal, "q-1").unwrap(), history);
    assert!(store.snapshot(&user("tenant-b"), &kept_id).is_ok());

    // History expires on its own clock, and deleting it leaves
    // snapshots alone.
    assert_eq!(store.sweep(700).unwrap().history, 1);
    assert_eq!(store.history(&principal, "q-1"), Err(StoreError::NotFound));
    store.record_history(&principal, "q-2", &history).unwrap();
    store.delete_history(&principal, "q-2").unwrap();
    assert!(store.snapshot(&user("tenant-b"), &kept_id).is_ok());

    let late = store.sweep(3_700).unwrap();
    assert_eq!(late.snapshots, vec![kept_id]);
    assert!(store.backend().is_empty());
}

#[test]
fn backend_faults_surface_as_typed_errors() {
    let principal = user("tenant-a");
    let parent = sign(spec("tenant-a", 100, RetentionClass::HotIntermediate));

    let mut full = RecommendationStore::open(MemoryBackend::with_max_records(1), policy());
    full.admit_parent(&principal, parent.envelope.clone())
        .unwrap();
    let page = parent
        .sign_page(parent.first_cursor(), "ranker", &key(1))
        .unwrap();
    assert_eq!(
        full.admit_page(&principal, page.envelope.clone()),
        Err(StoreError::QuotaExceeded)
    );

    let mut down = store();
    let id = admit_all(&mut down, &principal, &parent);
    down.backend_mut().set_unavailable(true);
    assert_eq!(down.snapshot(&principal, &id), Err(StoreError::Unavailable));
    assert_eq!(down.sweep(1_000_000), Err(StoreError::Unavailable));
    down.backend_mut().set_unavailable(false);
    assert_eq!(down.pages(&principal, &id).unwrap().len(), 2);
}

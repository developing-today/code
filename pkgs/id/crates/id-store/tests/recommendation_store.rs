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
    Versioned,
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
    store
        .admit_parent(&principal, parent.envelope.clone())
        .unwrap();
    let generation = store
        .set_legal_hold(&principal, &idem("hold"), &parent.id, true, None)
        .unwrap();
    let held = store.legal_hold(&principal, &parent.id).unwrap();
    assert_eq!(
        store.set_legal_hold(
            &principal,
            &idem("release"),
            &parent.id,
            false,
            Some(generation)
        ),
        Err(StoreError::QuotaExceeded)
    );
    let mut store = RecommendationStore::open(store.into_backend(), policy());
    assert_eq!(store.legal_hold(&principal, &parent.id).unwrap(), held);
    assert_eq!(
        store.set_legal_hold(
            &principal,
            &idem("release"),
            &parent.id,
            false,
            Some(generation)
        ),
        Err(StoreError::QuotaExceeded)
    );
    store.sweep(161).unwrap();
    assert!(store.snapshot(&principal, &parent.id).is_ok());
}

/// Oracle: neither the hold nor its receipt is published when either insert
/// exceeds the shipped MemoryBackend capacity.
#[test]
fn failed_hold_placement_capacity_has_no_partial_state() {
    for capacity in [1, 2] {
        let principal = admin("tenant-a");
        let parent = sign(spec("tenant-a", 100, RetentionClass::HotIntermediate));
        let mut store =
            RecommendationStore::open(MemoryBackend::with_max_records(capacity), policy());
        store
            .admit_parent(&principal, parent.envelope.clone())
            .unwrap();
        let baseline = store.backend().scan("").unwrap();
        for _ in 0..2 {
            assert_eq!(
                store.set_legal_hold(&principal, &idem("hold"), &parent.id, true, None),
                Err(StoreError::QuotaExceeded)
            );
            assert_eq!(store.backend().scan("").unwrap(), baseline);
            store = RecommendationStore::open(store.into_backend(), policy());
        }
        assert_eq!(
            store.legal_hold(&principal, &parent.id).unwrap().generation,
            None
        );
    }
}

/// Deterministic fault at a selected put/delete boundary, with the same
/// publish-on-success transaction oracle as MemoryBackend.
#[derive(Clone)]
struct FaultBackend {
    inner: MemoryBackend,
    fail_at: Option<usize>,
    writes: usize,
}

impl FaultBackend {
    fn arm(&mut self, fail_at: Option<usize>) {
        self.fail_at = fail_at;
        self.writes = 0;
    }

    fn before_write(&mut self) -> Result<(), StoreError> {
        self.writes += 1;
        if self.fail_at == Some(self.writes) {
            Err(StoreError::Unavailable)
        } else {
            Ok(())
        }
    }
}

impl RecordBackend for FaultBackend {
    fn transaction<R>(
        &mut self,
        operation: impl FnOnce(&mut Self) -> Result<R, StoreError>,
    ) -> Result<R, StoreError> {
        let mut candidate = self.clone();
        let result = operation(&mut candidate)?;
        *self = candidate;
        Ok(result)
    }

    fn get(&self, key: &str) -> Result<Option<Versioned>, StoreError> {
        self.inner.get(key)
    }

    fn put(&mut self, key: &str, expected: Option<u64>, bytes: Vec<u8>) -> Result<u64, StoreError> {
        self.before_write()?;
        self.inner.put(key, expected, bytes)
    }

    fn delete(&mut self, key: &str, expected: u64) -> Result<(), StoreError> {
        self.before_write()?;
        self.inner.delete(key, expected)
    }

    fn scan(&self, prefix: &str) -> Result<Vec<(String, Versioned)>, StoreError> {
        self.inner.scan(prefix)
    }
}

fn fault_store(backend: MemoryBackend) -> RecommendationStore<FaultBackend> {
    RecommendationStore::open(
        FaultBackend {
            inner: backend,
            fail_at: None,
            writes: 0,
        },
        policy(),
    )
}

/// Oracle: every failed write leaves the complete committed state unchanged;
/// clearing the fault converges to one receipt/generation across retries/reopen.
#[test]
fn hold_fault_boundaries_preserve_state_and_recover() {
    for release in [false, true] {
        for fail_at in 1..=2 {
            let principal = admin("tenant-a");
            let parent = sign(spec("tenant-a", 100, RetentionClass::HotIntermediate));
            let mut original = store();
            original
                .admit_parent(&principal, parent.envelope.clone())
                .unwrap();
            let expected = if release {
                Some(
                    original
                        .set_legal_hold(&principal, &idem("initial"), &parent.id, true, None)
                        .unwrap(),
                )
            } else {
                None
            };
            let mut store = fault_store(original.into_backend());
            let baseline = store.backend().scan("").unwrap();
            store.backend_mut().arm(Some(fail_at));
            assert_eq!(
                store.set_legal_hold(&principal, &idem("change"), &parent.id, !release, expected),
                Err(StoreError::Unavailable)
            );
            assert_eq!(store.backend().scan("").unwrap(), baseline);
            let mut store = RecommendationStore::open(store.into_backend(), policy());
            assert_eq!(
                store.legal_hold(&principal, &parent.id).unwrap().generation,
                expected
            );
            // The failed operation created neither a receipt nor an advanced CAS.
            store.backend_mut().arm(None);
            let generation = store
                .set_legal_hold(&principal, &idem("change"), &parent.id, !release, expected)
                .unwrap();
            let mut store = RecommendationStore::open(store.into_backend(), policy());
            assert_eq!(
                store.set_legal_hold(&principal, &idem("change"), &parent.id, !release, expected),
                Ok(generation)
            );
            assert_eq!(
                store.set_legal_hold(
                    &principal,
                    &idem("change"),
                    &parent.id,
                    release,
                    Some(generation)
                ),
                Err(StoreError::Conflict)
            );
            assert_eq!(
                store.legal_hold(&principal, &parent.id).unwrap().held,
                !release
            );
        }
    }
}

/// Oracle: comparison creation/release and all page/parent/hold deletions are
/// atomic with their receipt; a failed operation must be byte-for-byte absent.
#[test]
fn sibling_mutation_fault_boundaries_are_atomic() {
    for operation in 0..3 {
        let boundaries = if operation == 2 { 5 } else { 2 };
        for fail_at in 1..=boundaries {
            let principal = admin("tenant-a");
            let before = sign(spec("tenant-a", 100, RetentionClass::HotIntermediate));
            let after = sign(later_spec("tenant-a", 200));
            let mut original = store();
            admit_all(&mut original, &principal, &before);
            original
                .admit_parent(&principal, after.envelope.clone())
                .unwrap();
            let comparison = if operation == 1 {
                Some(
                    original
                        .compare(&principal, &idem("initial"), &before.id, &after.id)
                        .unwrap(),
                )
            } else {
                None
            };
            if operation == 2 {
                // Keep an unheld hold record so deletion covers every key kind.
                original
                    .set_legal_hold(&principal, &idem("unheld"), &before.id, false, None)
                    .unwrap();
            }
            let mut store = fault_store(original.into_backend());
            let baseline = store.backend().scan("").unwrap();
            store.backend_mut().arm(Some(fail_at));
            let mutate =
                |store: &mut RecommendationStore<FaultBackend>| -> Result<u64, StoreError> {
                    match operation {
                        0 => store
                            .compare(&principal, &idem("change"), &before.id, &after.id)
                            .map(|_| 1),
                        1 => store
                            .release_comparison(
                                &principal,
                                &idem("change"),
                                comparison.as_ref().unwrap(),
                            )
                            .map(u64::from),
                        _ => store
                            .delete(&principal, &idem("change"), &before.id)
                            .map(|n| n as u64),
                    }
                };
            assert_eq!(
                mutate(&mut store),
                Err(StoreError::Unavailable),
                "operation {operation}, boundary {fail_at}"
            );
            assert_eq!(store.backend().scan("").unwrap(), baseline);
            let mut store = RecommendationStore::open(store.into_backend(), policy());
            store.backend_mut().arm(None);
            let result = mutate(&mut store).unwrap();
            let mut store = RecommendationStore::open(store.into_backend(), policy());
            assert_eq!(mutate(&mut store), Ok(result));
            // One shared namespace: the successful key cannot be used for a hold.
            assert_eq!(
                store.set_legal_hold(&principal, &idem("change"), &after.id, true, None),
                Err(StoreError::Conflict)
            );
        }
    }
}

proptest::proptest! {
    /// Oracle: the transaction model publishes the whole batch or its exact
    /// pre-state, including the generation counter, regardless of failure index.
    #[test]
    fn memory_transaction_matches_atomic_batch_model(count in 1usize..20, fail_at in 0usize..21) {
        let mut backend = MemoryBackend::new();
        let result = backend.transaction(|backend| {
            for index in 0..count {
                if index == fail_at { return Err(StoreError::Unavailable); }
                backend.put(&index.to_string(), None, vec![42])?;
            }
            Ok(())
        });
        let committed = fail_at >= count;
        proptest::prop_assert_eq!(result.is_ok(), committed);
        proptest::prop_assert_eq!(backend.len(), if committed { count } else { 0 });
        let next = backend.put("next", None, vec![]).unwrap();
        proptest::prop_assert_eq!(next, if committed { count as u64 + 1 } else { 1 });
    }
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

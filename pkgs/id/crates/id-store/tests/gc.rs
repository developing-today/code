//! Resumable generation-conditional large-object collector (slice
//! C9137-02, issue #10170; design part C §"#9137 GC (S2.14–S2.15,
//! S2.19)").
//!
//! Oracle: **model** — restart and page races and a delayed stale
//! delete leave `g+1` intact; referenced generations survive; the
//! no-delete mode is selected absent fence or non-reuse proof; the
//! largest reclaimable candidate is first. The verifier is the
//! reference-generation authority itself plus an exact-key object store
//! fixture whose surviving keys are read back after every scenario.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_store::gc::{
    Budget, Candidate, CandidateState, CollectionBasis, CollectionManifest, CollectorMode,
    KeepReason, MemoryObjectStore,
};
use id_store::reference_generation::{CanonicalId, GenerationAuthority, PhysicalKey};

const GRACE: u64 = 10;
const WIDE: Budget = Budget {
    objects: usize::MAX,
    bytes: u64::MAX,
};

fn content(n: u8) -> CanonicalId {
    let mut content_id = [0u8; 32];
    content_id[0] = n;
    let mut payload_id = [0u8; 32];
    payload_id[0] = 128 + n;
    CanonicalId {
        content_id,
        payload_id,
    }
}

fn id(n: u8) -> [u8; 32] {
    let mut out = [0u8; 32];
    out[0] = n;
    out
}

fn proven() -> GenerationAuthority {
    let mut authority = GenerationAuthority::new();
    authority.attest_fence_proven();
    authority.attest_non_reuse_proven();
    authority
}

const fn candidate(content: CanonicalId, bytes: u64) -> Candidate {
    Candidate {
        content,
        bytes,
        basis: CollectionBasis::Unreferenced,
    }
}

/// Registers each content and stores its generation-0 bytes.
fn world(
    authority: &mut GenerationAuthority,
    sizes: &[(u8, u64)],
) -> (MemoryObjectStore, Vec<Candidate>) {
    let mut store = MemoryObjectStore::new();
    let mut candidates = Vec::new();
    for (n, bytes) in sizes {
        let key = authority.register(content(*n)).unwrap();
        store.put(key, *bytes);
        candidates.push(candidate(content(*n), *bytes));
    }
    (store, candidates)
}

fn key(n: u8, generation: u64) -> PhysicalKey {
    PhysicalKey {
        content_id: content(n).content_id,
        generation,
    }
}

#[test]
fn largest_reclaimable_candidate_is_first() {
    let mut authority = proven();
    let (mut store, candidates) = world(&mut authority, &[(1, 10), (2, 500), (3, 70), (4, 500)]);
    let mut manifest = CollectionManifest::plan(&authority, &candidates, GRACE);
    assert_eq!(manifest.mode, CollectorMode::Delete);
    let order: Vec<u8> = manifest
        .entries
        .iter()
        .map(|entry| entry.candidate.content.content_id[0])
        .collect();
    assert_eq!(order, [2, 4, 3, 1]);

    // A one-object budget fences only the largest.
    let one = Budget {
        objects: 1,
        bytes: u64::MAX,
    };
    let report = manifest.step(&mut authority, &mut store, 0, one);
    assert_eq!(report.fenced, 1);
    assert!(report.budget_exhausted);
    assert!(matches!(
        manifest.entries[0].state,
        CandidateState::Fenced(_)
    ));
    assert_eq!(manifest.entries[1].state, CandidateState::Pending);

    manifest.step(&mut authority, &mut store, 0, WIDE);
    // After grace a byte budget lets the largest go first and stops
    // before the next would pass it.
    let bytes = Budget {
        objects: usize::MAX,
        bytes: 600,
    };
    let report = manifest.step(&mut authority, &mut store, GRACE, bytes);
    assert_eq!(report.reclaimed_bytes[&CollectionBasis::Unreferenced], 500);
    assert!(report.budget_exhausted);
    assert_eq!(store.deletes_issued(), [key(2, 0)]);
    manifest.step(&mut authority, &mut store, GRACE, WIDE);
    assert!(manifest.is_complete());
    assert_eq!(store.stored_bytes(), 0);
    assert_eq!(
        store.deletes_issued(),
        [key(2, 0), key(4, 0), key(3, 0), key(1, 0)]
    );
}

#[test]
fn no_delete_mode_is_selected_absent_either_proof() {
    for (fence_proven, non_reuse_proven) in [(false, false), (true, false), (false, true)] {
        let mut authority = GenerationAuthority::new();
        if fence_proven {
            authority.attest_fence_proven();
        }
        if non_reuse_proven {
            authority.attest_non_reuse_proven();
        }
        let (mut store, candidates) = world(&mut authority, &[(1, 40), (2, 60)]);
        let before = authority.clone();
        let mut manifest = CollectionManifest::plan(&authority, &candidates, GRACE);
        assert_eq!(manifest.mode, CollectorMode::NoDelete);
        let report = manifest.step(&mut authority, &mut store, 1_000, WIDE);
        assert_eq!(report.would_reclaim_bytes, 100);
        assert_eq!(report.fenced, 0);
        assert!(report.reclaimed.is_empty());
        // Nothing was fenced, recorded or deleted.
        assert_eq!(authority, before);
        assert_eq!(store.stored_bytes(), 100);
        assert!(store.deletes_issued().is_empty());
        assert!(authority.is_retrievable(&content(1)));
    }
}

#[test]
fn referenced_generations_survive() {
    let mut authority = proven();
    let (mut store, candidates) = world(&mut authority, &[(1, 10), (2, 20), (3, 30), (4, 40)]);
    let mut manifest = CollectionManifest::plan(&authority, &candidates, GRACE);

    // After planning, a reference, an open intent and a valid lease
    // arrive: each is a late writer racing the collector.
    authority.commit_reference(&content(1), id(1)).unwrap();
    authority.open_intent(&content(2), id(2)).unwrap();
    authority.acquire_lease(&content(3), id(3), 50).unwrap();

    let report = manifest.step(&mut authority, &mut store, 0, WIDE);
    assert_eq!(report.fenced, 1);
    assert_eq!(report.kept[&KeepReason::Referenced], 1);
    assert_eq!(report.kept[&KeepReason::IntentPending], 1);
    assert_eq!(report.kept[&KeepReason::Leased], 1);
    manifest.step(&mut authority, &mut store, GRACE, WIDE);
    assert!(manifest.is_complete());

    for n in 1..=3 {
        assert!(store.contains(&key(n, 0)), "content {n} lost its bytes");
        assert!(authority.is_retrievable(&content(n)));
    }
    assert!(!store.contains(&key(4, 0)));
    // The kept contents remain referenceable: nothing fenced them.
    authority.commit_intent(&content(2), &id(2), id(4)).unwrap();
}

#[test]
fn delete_waits_for_grace() {
    let mut authority = proven();
    let (mut store, candidates) = world(&mut authority, &[(1, 10)]);
    let mut manifest = CollectionManifest::plan(&authority, &candidates, GRACE);
    manifest.step(&mut authority, &mut store, 5, WIDE);
    let report = manifest.step(&mut authority, &mut store, 5 + GRACE - 1, WIDE);
    assert_eq!(report.waiting_grace, 1);
    assert!(store.contains(&key(1, 0)));
    let report = manifest.step(&mut authority, &mut store, 5 + GRACE, WIDE);
    assert_eq!(report.reclaimed[&CollectionBasis::Unreferenced], 1);
    assert!(!store.contains(&key(1, 0)));
}

#[test]
fn delayed_stale_delete_leaves_the_resurrected_generation_intact() {
    let mut authority = proven();
    let (mut store, candidates) = world(&mut authority, &[(1, 10)]);
    let mut manifest = CollectionManifest::plan(&authority, &candidates, GRACE);
    manifest.step(&mut authority, &mut store, 0, WIDE);
    let fenced = manifest.clone();

    // While g = 0 waits out grace, a writer resurrects the content at
    // g+1 under a new key and references it.
    let next = authority.begin_resurrection(&content(1)).unwrap();
    assert_eq!(next, key(1, 1));
    store.put(next, 10);
    authority.commit_resurrection(&content(1)).unwrap();
    authority.commit_reference(&content(1), id(9)).unwrap();

    // The delete of g's captured key runs late, and a stale saved copy
    // of the manifest replays it again after a restart.
    manifest.step(&mut authority, &mut store, GRACE, WIDE);
    let mut stale = fenced;
    let report = stale.step(&mut authority, &mut store, GRACE + 100, WIDE);
    assert_eq!(report.reclaimed[&CollectionBasis::Unreferenced], 1);

    assert_eq!(store.deletes_issued(), [key(1, 0), key(1, 0)]);
    assert!(!store.contains(&key(1, 0)));
    assert!(store.contains(&next), "g+1 bytes must survive");
    assert!(authority.key_retrievable(&next));
    assert!(authority.is_retrievable(&content(1)));
    assert_eq!(authority.current_key(&content(1)).unwrap(), next);
}

#[test]
fn a_moved_generation_is_not_collected_under_an_old_plan() {
    let mut authority = proven();
    let (mut store, candidates) = world(&mut authority, &[(1, 10)]);
    let old_plan = CollectionManifest::plan(&authority, &candidates, GRACE);

    // Another collection reclaims g = 0, then the content comes back
    // at g+1, live and unreferenced.
    let mut first = old_plan.clone();
    first.step(&mut authority, &mut store, 0, WIDE);
    first.step(&mut authority, &mut store, GRACE, WIDE);
    let next = authority.begin_resurrection(&content(1)).unwrap();
    store.put(next, 10);
    authority.commit_resurrection(&content(1)).unwrap();

    // The old plan was made against g = 0; it must not fence g+1.
    let mut replay = old_plan;
    let report = replay.step(&mut authority, &mut store, GRACE + 1, WIDE);
    assert_eq!(report.fenced, 0);
    assert_eq!(report.kept[&KeepReason::GenerationMoved], 1);
    assert!(store.contains(&next));
    assert!(authority.is_retrievable(&content(1)));
}

#[test]
fn interrupted_collection_resumes_from_a_saved_manifest() {
    let mut authority = proven();
    let (mut store, candidates) = world(&mut authority, &[(1, 10), (2, 20), (3, 30)]);
    let mut manifest = CollectionManifest::plan(&authority, &candidates, GRACE);
    manifest.step(&mut authority, &mut store, 0, WIDE);

    // The physical store fails the first delete: the authority has
    // recorded it but the bytes remain. The process then restarts from
    // the saved manifest and the persisted authority.
    store.fail_next_deletes(1);
    let report = manifest.step(
        &mut authority,
        &mut store,
        GRACE,
        Budget {
            objects: 1,
            bytes: u64::MAX,
        },
    );
    assert_eq!(report.retry, 1);
    assert!(store.contains(&key(3, 0)));
    let saved = manifest.clone();
    let mut authority = authority.clone();
    let mut resumed = saved;
    while !resumed.is_complete() {
        resumed.step(
            &mut authority,
            &mut store,
            GRACE,
            Budget {
                objects: 1,
                bytes: u64::MAX,
            },
        );
    }
    assert_eq!(store.stored_bytes(), 0);
    // Each key was deleted exactly once by the store.
    assert_eq!(store.deletes_issued(), [key(3, 0), key(2, 0), key(1, 0)]);
    for entry in &resumed.entries {
        assert!(matches!(entry.state, CandidateState::Reclaimed(_)));
    }
}

#[test]
fn chunks_reclaim_independently_and_overrides_are_reported_apart() {
    let mut authority = proven();
    // Contents 1–3 are the chunks of one file; chunk 2 is still shared
    // with another file.
    let (mut store, mut candidates) = world(&mut authority, &[(1, 64), (2, 64), (3, 32), (4, 8)]);
    authority.commit_reference(&content(2), id(7)).unwrap();
    candidates[3].basis = CollectionBasis::AdminOverride;
    // A content proposed twice is planned once, at its larger size.
    candidates.push(candidate(content(3), 16));

    let mut manifest = CollectionManifest::plan(&authority, &candidates, GRACE);
    assert_eq!(manifest.entries.len(), 4);
    manifest.step(&mut authority, &mut store, 0, WIDE);
    let report = manifest.step(&mut authority, &mut store, GRACE, WIDE);
    assert_eq!(report.reclaimed[&CollectionBasis::Unreferenced], 2);
    assert_eq!(report.reclaimed_bytes[&CollectionBasis::Unreferenced], 96);
    assert_eq!(report.reclaimed[&CollectionBasis::AdminOverride], 1);
    assert_eq!(report.reclaimed_bytes[&CollectionBasis::AdminOverride], 8);
    assert!(store.contains(&key(2, 0)));
    assert!(!store.contains(&key(1, 0)));
    assert!(!store.contains(&key(3, 0)));
}

#[test]
fn unknown_or_already_fenced_contents_are_kept_at_plan_time() {
    let mut authority = proven();
    let (mut store, mut candidates) = world(&mut authority, &[(1, 10)]);
    authority.fence_tombstone(&content(1), 0).unwrap();
    candidates.push(candidate(content(9), 99));
    let mut manifest = CollectionManifest::plan(&authority, &candidates, GRACE);
    assert_eq!(
        manifest.entries[0].state,
        CandidateState::Kept(KeepReason::Unknown)
    );
    assert_eq!(
        manifest.entries[1].state,
        CandidateState::Kept(KeepReason::GenerationMoved)
    );
    assert!(manifest.is_complete());
    let report = manifest.step(&mut authority, &mut store, GRACE, WIDE);
    assert_eq!(report, Default::default());
    assert!(store.contains(&key(1, 0)));
}

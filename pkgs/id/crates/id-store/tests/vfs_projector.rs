//! The VFS harvester seam (#18489, first slice; design H3 #14179 §7
//! and §8).
//!
//! Oracles:
//! - **Golden.** The H3 §7 walk over the H1 vector records: six
//!   asserts at S0, nothing at S1, one assert at S2, a release each at
//!   T0 and T1, nothing at T2, the rows rebuilt from the bucket at M0
//!   and M1, and replays skipped.
//! - **Equivalence.** For random streams, the immediate path, the
//!   batch path in random chunk sizes and a rebuild from the bucket give
//!   the same rows and cursor, and both paths the same signals.
//! - **Single writer.** A rival projector committing between another's
//!   load and commit leaves the state one projector would have, with no
//!   signal twice.
//! - **Crash points.** A store that dies before or after any commit,
//!   and a seal that dies between upload and commit, converge on the
//!   next run.
//! - **Traceability.** The §5.2 audit passes on the golden and random
//!   streams, accepts a stale tombstone after a delete, and flags the
//!   tampered rows.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod vfs_fixture;

use std::collections::{BTreeMap, BTreeSet};

use id_core::hash_profile::ProfileDispatch;
use proptest::prelude::*;

use id_store::location_index::{LocationState, ScopeCursor, TombstoneKind};
use id_store::vfs_manifest::{EpochKey, Layout};
use id_store::vfs_projector::{
    AuditProblem, FoldRecord, MemoryStore, ProjectError, ReferenceSignal, RunError, RunOutcome,
    ScopeState, ScopeStore, SealError, SignalKind, StoreError, audit, folded_records, publish, run,
    seal_scope,
};
use id_store::vfs_rebuild::{Rebuilt, rebuild};
use id_store::vfs_rows::VfsRow;

use vfs_fixture::{
    GENESIS, Located, NAMESPACE, Producer, SIGNER, TENANT, key, located, vector, vectors,
};

fn dispatch() -> ProfileDispatch {
    ProfileDispatch::default()
}

/// A scope's bucket and store, with every record published before it
/// folds.
struct Harness {
    bucket: BTreeMap<String, Vec<u8>>,
    layout: Layout,
    store: MemoryStore,
}

impl Harness {
    fn new() -> Self {
        Self {
            bucket: BTreeMap::new(),
            layout: Layout::new(NAMESPACE, TENANT),
            store: MemoryStore::new(),
        }
    }

    fn publish(&mut self, records: &[FoldRecord]) {
        for record in records {
            publish(&mut self.bucket, &self.layout, record).unwrap();
        }
    }

    fn run(&mut self, records: &[FoldRecord], chunk: usize) -> RunOutcome {
        self.publish(records);
        run(
            &mut self.store,
            NAMESPACE,
            TENANT,
            records,
            chunk,
            &dispatch(),
        )
        .unwrap()
    }

    fn seal(&mut self) -> Option<EpochKey> {
        seal_scope(&mut self.store, &mut self.bucket, SIGNER, &key())
            .unwrap()
            .map(|sealed| sealed.epoch)
    }

    fn state(&self) -> ScopeState {
        self.store.load().unwrap()
    }

    fn rebuild(&self, at: Option<EpochKey>) -> Rebuilt {
        rebuild(&self.bucket, NAMESPACE, TENANT, at, &dispatch()).unwrap()
    }

    /// The §5.2 audit of `rows` against the chain sealed up to `at`.
    fn audit(&self, rows: &[VfsRow], at: Option<EpochKey>) -> Vec<(String, AuditProblem)> {
        let rebuilt = self.rebuild(at);
        let folded = folded_records(&self.bucket, &rebuilt.chain, &dispatch());
        audit(rows, &folded)
            .into_iter()
            .map(|finding| (finding.locator, finding.problem))
            .collect()
    }
}

fn tagged(located: &Located) -> String {
    located.identity().1
}

fn signals(state: &ScopeState) -> Vec<(SignalKind, String)> {
    state
        .outbox()
        .iter()
        .map(|signal| (signal.kind, signal.locator.clone()))
        .collect()
}

/// The H3 §7 records: S0, S1, S2, T0, T1, T2.
fn golden_records() -> Vec<FoldRecord> {
    let mut producer = Producer::new();
    let s0 = producer.snapshot(&vectors(&GENESIS));
    let mut names = GENESIS;
    names[1] = "r2-upload-renamed";
    let s1 = producer.snapshot(&vectors(&names));
    names[3] = "laptop-incoming-moved";
    let s2 = producer.snapshot(&vectors(&names));
    let t0 = producer.tombstone(TombstoneKind::Delete, &vector("laptop-incoming"));
    let t1 = producer.tombstone(TombstoneKind::Delete, &vector("drive-shared"));
    let t2 = producer.tombstone(TombstoneKind::Stale, &vector("tar-member"));
    vec![s0, s1, s2, t0, t1, t2]
}

#[test]
fn golden_walk_folds_signals_and_seals() {
    let records = golden_records();
    let mut harness = Harness::new();

    harness.run(&records[..1], 1);
    let state = harness.state();
    assert_eq!(state.outbox().len(), 6);
    assert!(state.outbox().iter().all(|s| s.kind == SignalKind::Assert));
    let m0 = harness.seal().unwrap();
    assert_eq!(m0.to_text(), "00000000000000000000.0.00000000000000000000");

    let mut seen = state.outbox().len();
    let mut per_record = Vec::new();
    for record in &records[1..] {
        harness.run(std::slice::from_ref(record), 1);
        let state = harness.state();
        per_record.push(signals(&state)[seen..].to_vec());
        seen = state.outbox().len();
    }
    assert_eq!(
        per_record,
        vec![
            vec![],
            vec![(SignalKind::Assert, tagged(&vector("laptop-incoming-moved")))],
            vec![(SignalKind::Release, tagged(&vector("laptop-incoming")))],
            vec![(SignalKind::Release, tagged(&vector("drive-shared")))],
            vec![],
        ]
    );
    let m1 = harness.seal().unwrap();
    assert_eq!(m1.to_text(), "00000000000000000002.1.00000000000000000002");

    let state = harness.state();
    let outbox = state.outbox();
    assert_eq!(
        outbox
            .iter()
            .filter(|s| s.kind == SignalKind::Assert)
            .count(),
        7
    );
    assert_eq!(
        outbox
            .iter()
            .filter(|s| s.kind == SignalKind::Release)
            .count(),
        2
    );
    let t1 = records[4].id().unwrap();
    let release = outbox
        .iter()
        .find(|s| s.cause == t1)
        .expect("T1 releases drive-shared");
    let json: serde_json::Value = serde_json::from_str(&release.canonical()).unwrap();
    assert_eq!(json["format"], "atlas.vfs-reference/v1");
    assert_eq!(json["kind"], "release");
    assert_eq!(json["epoch"], "00000000000000000002.1.00000000000000000001");
    assert_eq!(json["namespace"], NAMESPACE);

    // The rows are the bucket's at M1: seven, with the delete-and-stale
    // states.
    let rows = state.rows();
    assert_eq!(rows, harness.rebuild(Some(m1)).rows);
    assert_eq!(rows.len(), 7);
    let state_of = |name: &str| {
        let locator = tagged(&vector(name));
        rows.iter()
            .find(|row| row.locator == locator)
            .unwrap()
            .state
    };
    assert_eq!(state_of("laptop-incoming"), LocationState::Deleted);
    assert_eq!(state_of("drive-shared"), LocationState::Deleted);
    assert_eq!(state_of("tar-member"), LocationState::Stale);
    assert_eq!(state_of("laptop-incoming-moved"), LocationState::Fresh);
    // The photo bytes keep four live references.
    let photos = vector("laptop-photos").content.to_string();
    assert_eq!(
        rows.iter()
            .filter(|row| row.content_id == photos && row.state != LocationState::Deleted)
            .count(),
        4
    );
    assert_eq!(harness.rebuild(Some(m0)).rows.len(), 6);
    assert_eq!(harness.audit(&rows, Some(m1)), Vec::new());

    // Replaying S1 and T0 changes nothing.
    let replay = harness.run(&[records[1].clone(), records[3].clone()], 2);
    assert_eq!((replay.folded, replay.skipped, replay.commits), (0, 2, 0));
    assert_eq!(harness.state(), state);

    // An unfolded tombstone behind the cursor is rejected for
    // re-issue, and nothing changes.
    let late = Producer::tombstone_at(0, 9, TombstoneKind::Delete, &vector("laptop-other"));
    let outcome = harness.run(&[late], 1);
    let rejected = outcome.rejected.unwrap();
    assert_eq!(
        rejected.error,
        ProjectError::BehindCursor {
            order: EpochKey::tombstone(0, 9)
        }
    );
    assert_eq!(harness.state(), state);
}

#[test]
fn a_rejected_record_stops_the_batch_after_what_folded() {
    let records = golden_records();
    let mut harness = Harness::new();
    // S2 before S1: S0 folds, S2 is not the head's successor.
    let outcome = harness.run(
        &[records[0].clone(), records[2].clone(), records[1].clone()],
        3,
    );
    assert_eq!(outcome.folded, 1);
    assert!(matches!(
        outcome.rejected.unwrap().error,
        ProjectError::Fold(_)
    ));
    assert_eq!(harness.state().epoch(), Some(EpochKey::snapshot(0)));
    // The reconciler folds the rest in order later.
    harness.run(&records[1..], 10);
    assert_eq!(harness.state().rows().len(), 7);
}

#[test]
fn acknowledged_signals_leave_the_outbox() {
    let mut harness = Harness::new();
    harness.run(&golden_records(), 6);
    let mut state = harness.state();
    let delivered: Vec<ReferenceSignal> = state.outbox()[..3].to_vec();
    state.acknowledge(&delivered);
    assert_eq!(state.outbox().len(), 6);
    assert!(delivered.iter().all(|d| !state.outbox().contains(d)));
}

#[test]
fn a_stale_tombstone_after_a_delete_traces() {
    let mut records = golden_records();
    let mut producer = Producer::new();
    // Re-derive the producer counters past the golden records.
    producer.next_generation = 3;
    producer.next_sequence = 3;
    records.push(producer.tombstone(TombstoneKind::Stale, &vector("drive-shared")));
    let mut harness = Harness::new();
    harness.run(&records, 4);
    harness.seal().unwrap();
    let rows = harness.state().rows();
    let drive = rows
        .iter()
        .find(|row| row.locator == tagged(&vector("drive-shared")))
        .unwrap();
    assert_eq!(drive.state, LocationState::Deleted);
    assert_eq!(
        drive.tombstone_ref.as_deref(),
        Some(records[6].id().unwrap().as_str())
    );
    assert_eq!(harness.audit(&rows, None), Vec::new());
}

#[test]
fn the_audit_flags_tampered_rows() {
    let records = golden_records();
    let mut harness = Harness::new();
    harness.run(&records, 6);
    let m1 = harness.seal().unwrap();
    let rows = harness.state().rows();
    let s0 = records[0].id().unwrap();
    let t2 = records[5].id().unwrap();
    let tamper = |name: &str, change: &dyn Fn(&mut VfsRow)| {
        let locator = tagged(&vector(name));
        let mut rows = rows.clone();
        let row = rows.iter_mut().find(|row| row.locator == locator).unwrap();
        change(row);
        let findings = harness.audit(&rows, Some(m1));
        assert!(
            findings.iter().all(|(at, _)| *at == locator),
            "{findings:?}"
        );
        findings
            .into_iter()
            .map(|(_, problem)| problem)
            .collect::<BTreeSet<_>>()
    };

    // A row whose sidecar_ref lacks the assertion.
    assert_eq!(
        tamper("laptop-incoming-moved", &|row| row.sidecar_ref = s0.clone()),
        BTreeSet::from([AuditProblem::SidecarLacksAssertion])
    );
    // A deleted row whose tombstone is stale.
    assert_eq!(
        tamper("tar-member", &|row| row.state = LocationState::Deleted),
        BTreeSet::from([AuditProblem::TombstoneKindMismatch])
    );
    // A deleted row naming another location's tombstone.
    assert_eq!(
        tamper("drive-shared", &|row| row.tombstone_ref = Some(t2.clone())),
        BTreeSet::from([AuditProblem::TombstoneTargetMismatch])
    );
    // A live row carrying a tombstone.
    assert!(
        tamper("laptop-other", &|row| row.tombstone_ref = Some(t2.clone()))
            .contains(&AuditProblem::LiveRowTombstoned)
    );
    // A deleted row shown live.
    assert!(
        tamper("laptop-incoming", &|row| {
            row.state = LocationState::Fresh;
            row.tombstone_ref = None;
        })
        .contains(&AuditProblem::LiveRowTombstoned)
    );
    // A row naming a snapshot that never folded, or an older one.
    assert_eq!(
        tamper("laptop-photos", &|row| row.sidecar_ref = t2.clone()),
        BTreeSet::from([AuditProblem::SidecarNotFolded])
    );
    assert_eq!(
        tamper("laptop-photos", &|row| {
            row.sidecar_ref = s0.clone();
            row.asserted_generation = 0;
        }),
        BTreeSet::from([AuditProblem::SidecarSuperseded])
    );
    // A stale row with no tombstone.
    assert_eq!(
        tamper("tar-member", &|row| row.tombstone_ref = None),
        BTreeSet::from([AuditProblem::TombstoneRefMissing])
    );
}

// ---- single writer and crash points (§1, §6) ---------------------

/// A store whose first commit lets a rival projector fold `rival`
/// first.
struct RacingStore {
    inner: MemoryStore,
    rival: Option<Vec<FoldRecord>>,
}

impl ScopeStore for RacingStore {
    fn load(&self) -> Option<ScopeState> {
        self.inner.load()
    }

    fn commit(
        &mut self,
        expected: Option<&ScopeCursor>,
        next: &ScopeState,
    ) -> Result<(), StoreError> {
        if let Some(rival) = self.rival.take() {
            run(&mut self.inner, NAMESPACE, TENANT, &rival, 2, &dispatch()).unwrap();
        }
        self.inner.commit(expected, next)
    }
}

#[test]
fn a_lost_swap_reloads_and_never_signals_twice() {
    let records = golden_records();
    let mut clean = MemoryStore::new();
    run(&mut clean, NAMESPACE, TENANT, &records, 2, &dispatch()).unwrap();

    let mut racing = RacingStore {
        inner: MemoryStore::new(),
        rival: Some(records[..4].to_vec()),
    };
    let outcome = run(&mut racing, NAMESPACE, TENANT, &records, 2, &dispatch()).unwrap();
    assert!(outcome.retries >= 1);
    let state = racing.inner.load().unwrap();
    assert_eq!(state, clean.load().unwrap());
    let keys: BTreeSet<_> = state
        .outbox()
        .iter()
        .map(ReferenceSignal::outbox_key)
        .collect();
    assert_eq!(keys.len(), state.outbox().len());
}

#[test]
fn two_projectors_on_one_scope_serialize() {
    let records = golden_records();
    let mut store = MemoryStore::new();
    run(&mut store, NAMESPACE, TENANT, &records[..1], 1, &dispatch()).unwrap();
    let cursor = store.load().unwrap().cursor();
    let mut a = store.load().unwrap();
    let mut b = store.load().unwrap();
    a.project(&records[1..3], &dispatch());
    b.project(&records[1..2], &dispatch());
    store.commit(Some(&cursor), &b).unwrap();
    assert_eq!(store.commit(Some(&cursor), &a), Err(StoreError::Conflict));
    assert_eq!(store.load().unwrap(), b);
}

/// A store that dies at commit number `at`, before or after writing.
struct FlakyStore {
    inner: MemoryStore,
    commits: usize,
    at: usize,
    after: bool,
}

impl ScopeStore for FlakyStore {
    fn load(&self) -> Option<ScopeState> {
        self.inner.load()
    }

    fn commit(
        &mut self,
        expected: Option<&ScopeCursor>,
        next: &ScopeState,
    ) -> Result<(), StoreError> {
        let this = self.commits;
        self.commits += 1;
        if this == self.at && !self.after {
            return Err(StoreError::Unavailable);
        }
        self.inner.commit(expected, next)?;
        if this == self.at {
            return Err(StoreError::Unavailable);
        }
        Ok(())
    }
}

#[test]
fn a_crash_at_any_commit_converges() {
    let records = golden_records();
    let mut clean = MemoryStore::new();
    let outcome = run(&mut clean, NAMESPACE, TENANT, &records, 2, &dispatch()).unwrap();
    let expected = clean.load().unwrap();
    for at in 0..outcome.commits {
        for after in [false, true] {
            let mut store = FlakyStore {
                inner: MemoryStore::new(),
                commits: 0,
                at,
                after,
            };
            assert_eq!(
                run(&mut store, NAMESPACE, TENANT, &records, 2, &dispatch()),
                Err(RunError::Store(StoreError::Unavailable))
            );
            run(&mut store, NAMESPACE, TENANT, &records, 2, &dispatch()).unwrap();
            assert_eq!(
                store.inner.load().unwrap(),
                expected,
                "at {at} after {after}"
            );
        }
    }
}

#[test]
fn a_seal_that_dies_before_its_commit_reuploads_the_same_bytes() {
    let records = golden_records();
    let mut harness = Harness::new();
    harness.run(&records, 6);
    let mut clean_bucket = harness.bucket.clone();
    let mut clean_store = harness.store.clone();
    let clean = seal_scope(&mut clean_store, &mut clean_bucket, SIGNER, &key())
        .unwrap()
        .unwrap();

    let mut flaky = FlakyStore {
        inner: harness.store.clone(),
        commits: 0,
        at: 0,
        after: false,
    };
    assert_eq!(
        seal_scope(&mut flaky, &mut harness.bucket, SIGNER, &key()),
        Err(SealError::Store(StoreError::Unavailable))
    );
    assert_eq!(harness.bucket[&clean.key], clean.bytes);
    let retried = seal_scope(&mut flaky, &mut harness.bucket, SIGNER, &key())
        .unwrap()
        .unwrap();
    assert_eq!(retried, clean);
    assert_eq!(flaky.inner.load().unwrap(), clean_store.load().unwrap());

    // Other bytes at the key are a divergence.
    let mut bucket = harness.bucket.clone();
    bucket.insert(clean.key.clone(), b"{}".to_vec());
    let mut fresh = Harness::new();
    fresh.run(&records, 6);
    assert_eq!(
        seal_scope(&mut fresh.store, &mut bucket, SIGNER, &key()),
        Err(SealError::Divergence { key: clean.key })
    );
}

// ---- equivalence (§8) --------------------------------------------

#[derive(Debug, Clone)]
enum Step {
    Snapshot(Vec<(usize, usize, u64, bool)>),
    Tombstone(usize, bool),
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        3 => prop::collection::vec((0usize..10, 0usize..3, 1u64..5_000, any::<bool>()), 0..5)
            .prop_map(Step::Snapshot),
        2 => (0usize..10, any::<bool>()).prop_map(|(slot, stale)| Step::Tombstone(slot, stale)),
    ]
}

fn stream(steps: Vec<Step>) -> Vec<FoldRecord> {
    let mut producer = Producer::new();
    let mut records = Vec::new();
    for step in steps {
        match step {
            Step::Snapshot(slots) => {
                let mut seen = BTreeSet::new();
                let items: Vec<Located> = slots
                    .into_iter()
                    .filter(|(slot, ..)| seen.insert(*slot % 10))
                    .map(|(slot, class, at, object)| located(slot, class, at, object))
                    .collect();
                records.push(producer.snapshot(&items));
            }
            Step::Tombstone(slot, stale) => {
                if producer.next_generation > 0 {
                    let kind = if stale {
                        TombstoneKind::Stale
                    } else {
                        TombstoneKind::Delete
                    };
                    records.push(producer.tombstone(kind, &located(slot, 0, 0, false)));
                }
            }
        }
    }
    records
}

fn sorted_signals(state: &ScopeState) -> Vec<ReferenceSignal> {
    let mut out = state.outbox().to_vec();
    out.sort();
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn immediate_batch_and_rebuild_agree(
        steps in prop::collection::vec(step(), 1..16),
        chunks in prop::collection::vec(1usize..7, 1..6),
    ) {
        let records = stream(steps);
        let mut immediate = Harness::new();
        let outcome = immediate.run(&records, 1);
        prop_assert!(outcome.rejected.is_none());
        let Some(state) = immediate.store.load() else {
            prop_assert!(records.is_empty());
            return Ok(());
        };

        // The batch path in random chunk sizes, over several runs.
        let mut batch = Harness::new();
        let mut start = 0;
        for (i, chunk) in chunks.iter().cycle().enumerate() {
            if start >= records.len() {
                break;
            }
            let end = (start + chunk * (i % 3 + 1)).min(records.len());
            batch.run(&records[start..end], *chunk);
            start = end;
        }
        let batched = batch.store.load().unwrap();
        prop_assert_eq!(batched.rows(), state.rows());
        prop_assert_eq!(batched.cursor(), state.cursor());
        prop_assert_eq!(sorted_signals(&batched), sorted_signals(&state));

        // Signals are transitions: no key twice, and every live row
        // holds one more assert than releases for its identity.
        let keys: BTreeSet<_> = state.outbox().iter().map(ReferenceSignal::outbox_key).collect();
        prop_assert_eq!(keys.len(), state.outbox().len());
        let mut balance: BTreeMap<(String, String), i64> = BTreeMap::new();
        for signal in state.outbox() {
            let delta = if signal.kind == SignalKind::Assert { 1 } else { -1 };
            *balance.entry((signal.content_id.clone(), signal.locator.clone())).or_default() += delta;
        }
        for row in state.rows() {
            let held = i64::from(row.state != LocationState::Deleted);
            prop_assert_eq!(balance.remove(&(row.content_id, row.locator)).unwrap_or(0), held);
        }
        prop_assert!(balance.values().all(|count| *count == 0));

        // The bucket rebuilds the same rows, and they trace.
        let epoch = immediate.seal().unwrap();
        let rebuilt = immediate.rebuild(Some(epoch));
        prop_assert_eq!(&rebuilt.rows, &state.rows());
        prop_assert!(immediate.audit(&rebuilt.rows, Some(epoch)).is_empty());
    }
}

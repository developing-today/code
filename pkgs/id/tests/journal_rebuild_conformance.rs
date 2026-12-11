//! Journal-rebuild conformance leg for every store profile
//! (#18872, IDEA-0493) — slice 1: the rebuild proof itself.
//!
//! Oracle (model): for each declared store profile, a deterministic
//! op stream is committed through the profile's own commit gate;
//! after every commit the profile's full state is rebuilt *purely*
//! from the journal plus the content-addressed blobs the journal
//! references, and the rebuilt state must equal both the adapter's
//! live state and an independent reference model, digest included
//! (the epoch/digest comparison shape of `vfs_rebuild`, #18488).
//! The journal here models the signed `LocalEvents` store the
//! client journal is (#18872 scoping verdict, comment 7370248020):
//! an append-only, op-ID-deduplicated record of applied commits
//! whose record values live in content-addressed blobs, never
//! inline. A rebuild that consulted live state would prove
//! nothing, so the rebuild function takes only the journal and
//! the blob store — and the missing-blob test below proves it
//! fails when the blobs do not back the journal.
//!
//! Scope honesty: the first leg below drives the simulated
//! adapters driven by the declared profiles, in the style of
//! `conformance.rs` (#10191) and `store_adapter_profiles.rs`
//! (#10174). The follow-on section then exercises the REAL
//! redb adapter: the same op stream committed through real
//! `redb` write transactions into an on-disk database, with the
//! rebuild read back from a freshly opened database file — no
//! in-memory state is shared between commit and rebuild. Turso
//! has no in-process real backend to exercise here (its adapter
//! is a remote HTTP service), so its leg stays simulated; what
//! "live state" means for an `UnknownUntilReadback` profile
//! mid-rebuild is pinned by an explicit accounting test below:
//! the journal, resolved by stable-ID readback, is the truth —
//! never the lost response. Slice 2 (the corruption cases: a
//! flipped blob byte and a tampered journal record must each
//! fail the proof) is included below; slice 3 (the admission
//! wire: the set of profiles the #18871 binding point admits is
//! exactly the set this leg proves, and an unknown profile is
//! refused at admission) closes the file.
//!
//! Profile coverage is keyed to the binding point #18871 landed:
//! a namespace definition may bind only a profile named in
//! `id_core::namespace_definition::KNOWN_STORE_PROFILES`, and every
//! such profile with a Rust `StoreProfile` declaration must have a
//! rebuild leg here. `indexeddb` is the one browser-owned profile;
//! its conformance lives in the TypeScript suite, exactly as in
//! `conformance.rs`'s capability-report test.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "../crates/id-store/src/port_adapter.rs"]
mod port_adapter;

use std::collections::{BTreeMap, HashSet};

use id_core::namespace_definition::{
    CoreKind, KNOWN_STORE_PROFILES, LocalRegistry, NamespaceDefinition, NamespaceError,
    NamespaceId, RegistryId, Token,
};
use id_core::port::{Port, PortError};
use port_adapter::{CommitAmbiguity, CommitOutcome, StoreProfile, redb_profile, turso_profile};

/// FNV-1a 64-bit digest of `bytes`, hex-encoded. The content
/// address of a blob in this harness: deterministic, and any
/// change to the bytes changes the address.
fn digest(bytes: &[u8]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

/// Content-addressed blob store: values are held by digest, and
/// the journal references them by digest only.
#[derive(Default)]
struct BlobStore {
    blobs: BTreeMap<String, Vec<u8>>,
}

impl BlobStore {
    fn put(&mut self, value: &[u8]) -> String {
        let address = digest(value);
        self.blobs.insert(address.clone(), value.to_vec());
        address
    }

    fn get(&self, address: &str) -> Option<&[u8]> {
        self.blobs.get(address).map(Vec::as_slice)
    }
}

/// One record write as the journal records it: the value is a
/// content address, never the bytes; `None` is a delete.
#[derive(Debug, Clone, PartialEq, Eq)]
struct JournalWrite {
    namespace: String,
    id: String,
    value: Option<String>,
}

/// One applied commit in the journal. `seq` is the entry's epoch:
/// the rebuild-at-epoch checks below pin state to journal length.
#[derive(Debug, Clone, PartialEq, Eq)]
struct JournalEntry {
    seq: u64,
    op_id: String,
    writes: Vec<JournalWrite>,
}

/// The append-only journal. Commits are deduplicated by stable
/// operation ID, exactly as the store deduplicates them: a
/// re-committed op appends nothing.
#[derive(Default)]
struct Journal {
    entries: Vec<JournalEntry>,
}

impl Journal {
    fn append(&mut self, op_id: &str, writes: Vec<JournalWrite>) -> bool {
        if self.entries.iter().any(|entry| entry.op_id == op_id) {
            return false;
        }
        let seq = self.entries.len() as u64;
        self.entries.push(JournalEntry {
            seq,
            op_id: op_id.to_string(),
            writes,
        });
        true
    }

    fn contains_op(&self, op_id: &str) -> bool {
        self.entries.iter().any(|entry| entry.op_id == op_id)
    }

    /// The current epoch: the number of applied commits.
    fn epoch(&self) -> u64 {
        self.entries.len() as u64
    }
}

/// Why a rebuild stopped: the proof fails, it does not guess.
#[derive(Debug, Clone, PartialEq, Eq)]
enum RebuildError {
    /// A journal entry references a blob the store does not hold.
    MissingBlob {
        /// The content address the journal names.
        address: String,
        /// The journal epoch whose entry names it.
        seq: u64,
    },
    /// A stored blob's bytes do not hash to the address the
    /// journal names for them.
    CorruptBlob {
        /// The content address the journal names.
        address: String,
        /// The journal epoch whose entry names it.
        seq: u64,
    },
}

type State = BTreeMap<(String, String), Vec<u8>>;

/// Rebuild full state from the journal and the blob store alone.
/// This is the proof the issue asks for: nothing here reads any
/// adapter's live state.
fn rebuild(journal: &Journal, blobs: &BlobStore) -> Result<State, RebuildError> {
    let mut state = State::new();
    for entry in &journal.entries {
        for write in &entry.writes {
            let key = (write.namespace.clone(), write.id.clone());
            match &write.value {
                Some(address) => {
                    let bytes = blobs
                        .get(address)
                        .ok_or_else(|| RebuildError::MissingBlob {
                            address: address.clone(),
                            seq: entry.seq,
                        })?;
                    if digest(bytes) != *address {
                        return Err(RebuildError::CorruptBlob {
                            address: address.clone(),
                            seq: entry.seq,
                        });
                    }
                    state.insert(key, bytes.to_vec());
                }
                None => {
                    state.remove(&key);
                }
            }
        }
    }
    Ok(state)
}

/// The digest of a state at an epoch: journal length plus every
/// record's content digest, in key order — the comparison shape
/// `vfs_rebuild` uses (rebuild at every sealed epoch equals the
/// incremental fold, digest included).
fn state_digest(state: &State, epoch: u64) -> String {
    let mut material = format!("epoch:{epoch}\n").into_bytes();
    for ((namespace, id), value) in state {
        material
            .extend_from_slice(format!("{namespace}\u{0}{id}\u{0}{}\n", digest(value)).as_bytes());
    }
    digest(&material)
}

/// One record write inside a commit, as the caller issues it;
/// `value: None` is a delete.
#[derive(Debug, Clone)]
struct Write {
    namespace: String,
    id: String,
    value: Option<Vec<u8>>,
}

fn put(namespace: &str, id: &str, value: &[u8]) -> Write {
    Write {
        namespace: namespace.to_string(),
        id: id.to_string(),
        value: Some(value.to_vec()),
    }
}

fn delete(namespace: &str, id: &str) -> Write {
    Write {
        namespace: namespace.to_string(),
        id: id.to_string(),
        value: None,
    }
}

/// The scope a set of writes spans, by the profiles' own terms
/// (same rule as the sibling suites).
fn scope_of(writes: &[Write]) -> port_adapter::AtomicScope {
    let namespaces: HashSet<&str> = writes
        .iter()
        .map(|write| write.namespace.as_str())
        .collect();
    if namespaces.len() > 1 {
        port_adapter::AtomicScope::WholeDatabase
    } else if writes.len() > 1 {
        port_adapter::AtomicScope::SingleNamespace
    } else {
        port_adapter::AtomicScope::SingleRecord
    }
}

/// The independent reference model: ground truth computed from
/// the script's declared outcomes only, never from the adapter.
#[derive(Default)]
struct ReferenceModel {
    records: State,
    applied_ops: HashSet<String>,
}

impl ReferenceModel {
    fn apply(&mut self, op_id: &str, writes: &[Write]) {
        if !self.applied_ops.insert(op_id.to_string()) {
            return;
        }
        for write in writes {
            let key = (write.namespace.clone(), write.id.clone());
            match &write.value {
                Some(value) => {
                    self.records.insert(key, value.clone());
                }
                None => {
                    self.records.remove(&key);
                }
            }
        }
    }
}

/// Faults the injector can arm for the next commit (same script
/// as the sibling suites).
#[derive(Default, Clone, Copy)]
struct Faults {
    drop_response_after_apply: bool,
    drop_request_before_apply: bool,
}

/// A simulated adapter: a declared profile in front of its live
/// state, its journal, and its blob store, with the fault
/// injector between caller and server. The journal records what
/// the server applied — a commit whose response was lost is in
/// the journal, and stable-ID readback against the journal is
/// what resolves its outcome, per the profile's declared rule.
struct SimulatedAdapter {
    profile: StoreProfile,
    live: State,
    journal: Journal,
    blobs: BlobStore,
    faults: Faults,
}

impl SimulatedAdapter {
    fn new(profile: StoreProfile) -> Self {
        Self {
            profile,
            live: State::new(),
            journal: Journal::default(),
            blobs: BlobStore::default(),
            faults: Faults::default(),
        }
    }

    fn commit(
        &mut self,
        op_id: &str,
        writes: &[Write],
        interactive: bool,
    ) -> Result<CommitOutcome, PortError> {
        // Declared-scope check first: refusal precedes any side
        // effect, journal included.
        self.profile.check_commit(scope_of(writes), interactive)?;
        let remote = self.profile.commit_ambiguity() == CommitAmbiguity::UnknownUntilReadback;
        if remote && self.faults.drop_request_before_apply {
            self.faults.drop_request_before_apply = false;
            return Ok(CommitOutcome::Unknown);
        }
        self.apply(op_id, writes);
        if remote && self.faults.drop_response_after_apply {
            self.faults.drop_response_after_apply = false;
            return Ok(CommitOutcome::Unknown);
        }
        Ok(CommitOutcome::Committed)
    }

    /// The server side of a commit: apply to live state and
    /// append the journal entry (values into the blob store
    /// first, so the journal only ever names content addresses).
    fn apply(&mut self, op_id: &str, writes: &[Write]) {
        let mut journal_writes = Vec::with_capacity(writes.len());
        for write in writes {
            let address = write.value.as_ref().map(|value| self.blobs.put(value));
            journal_writes.push(JournalWrite {
                namespace: write.namespace.clone(),
                id: write.id.clone(),
                value: address,
            });
        }
        if !self.journal.append(op_id, journal_writes) {
            return; // Stable op ID already applied: exactly once.
        }
        for write in writes {
            let key = (write.namespace.clone(), write.id.clone());
            match &write.value {
                Some(value) => {
                    self.live.insert(key, value.clone());
                }
                None => {
                    self.live.remove(&key);
                }
            }
        }
    }

    /// Resolve a reported outcome the only way the profile
    /// allows: stable-ID readback — here, against the journal,
    /// which is the store's own record of what it applied.
    fn resolve(&self, op_id: &str, reported: CommitOutcome) -> CommitOutcome {
        let readback = match reported {
            CommitOutcome::Unknown => Some(self.journal.contains_op(op_id)),
            _ => None,
        };
        self.profile.resolve_outcome(reported, readback)
    }
}

/// The rebuild proof after one step: rebuilt state equals live
/// state equals the reference model, digests included, at the
/// journal's current epoch.
fn assert_rebuild_proof(adapter: &SimulatedAdapter, model: &ReferenceModel, step: &str) {
    let rebuilt = rebuild(&adapter.journal, &adapter.blobs)
        .unwrap_or_else(|error| panic!("step {step}: rebuild failed the proof: {error:?}"));
    assert_eq!(
        rebuilt, adapter.live,
        "step {step}: rebuilt state diverged from live state"
    );
    assert_eq!(
        rebuilt, model.records,
        "step {step}: rebuilt state diverged from the reference model"
    );
    assert_eq!(
        state_digest(&rebuilt, adapter.journal.epoch()),
        state_digest(&adapter.live, adapter.journal.epoch()),
        "step {step}: rebuilt digest diverged at epoch {}",
        adapter.journal.epoch()
    );
}

/// The deterministic op stream, driven against one profile. The
/// same script runs for every profile; expectations follow the
/// profile's declared ambiguity rule, resolved by readback.
fn run_rebuild_script(profile: StoreProfile) {
    let mut adapter = SimulatedAdapter::new(profile);
    let mut model = ReferenceModel::default();

    // Commit and check the proof after the step. A step the
    // profile refuses must leave journal, live state, and model
    // untouched.
    macro_rules! step {
        ($name:expr, $op:expr, $writes:expr, $interactive:expr) => {{
            let result = adapter.commit($op, $writes, $interactive);
            match result {
                Ok(CommitOutcome::Committed) => model.apply($op, $writes),
                Ok(other) => panic!("step {}: unexpected outcome {other:?}", $name),
                Err(error) => panic!("step {}: unexpected refusal {error:?}", $name),
            }
            assert_rebuild_proof(&adapter, &model, $name);
        }};
    }
    step!(
        "single put",
        "op-1",
        &[put("groups", "g1", b"alpha")],
        false
    );
    step!(
        "single-namespace batch",
        "op-2",
        &[put("groups", "g2", b"beta"), put("groups", "g3", b"gamma")],
        false
    );
    // A cross-namespace commit is whole-database scope: redb
    // declares it unconditionally; Turso declares it only under
    // the interactive-transaction condition, so the script meets
    // the condition (the refusal case is covered by the sibling
    // suites and by `refused_commit_journals_nothing` below).
    step!(
        "cross-namespace batch",
        "op-3",
        &[put("groups", "g4", b"delta"), put("tags", "t1", b"red")],
        true
    );
    step!(
        "overwrite",
        "op-4",
        &[put("groups", "g1", b"alpha-2")],
        false
    );
    step!("delete", "op-5", &[delete("groups", "g2")], false);
    step!(
        "re-put after delete",
        "op-6",
        &[put("groups", "g2", b"beta-2")],
        false
    );
    // Re-committing a stable op ID applies exactly once: no new
    // journal entry, no state change, proof still green.
    let epoch_before = adapter.journal.epoch();
    step!(
        "duplicate op id",
        "op-3",
        &[put("groups", "g4", b"delta"), put("tags", "t1", b"red")],
        true
    );
    assert_eq!(
        adapter.journal.epoch(),
        epoch_before,
        "duplicate op ID must not append a journal entry"
    );

    // The fault leg, under each profile's declared ambiguity
    // rule. For a definitive (local) profile the same script is
    // inert: there is no response to lose. For an
    // unknown-until-readback profile the outcome resolves only
    // by stable-ID readback against the journal.
    adapter.faults.drop_response_after_apply = true;
    let writes = [put("tags", "t2", b"blue")];
    let reported = adapter.commit("op-lost-response", &writes, false).unwrap();
    match adapter.profile.commit_ambiguity() {
        CommitAmbiguity::Definitive => {
            assert_eq!(reported, CommitOutcome::Committed);
            model.apply("op-lost-response", &writes);
        }
        CommitAmbiguity::UnknownUntilReadback => {
            assert_eq!(reported, CommitOutcome::Unknown);
            // The server applied it — it is in the journal — and
            // readback, not the lost response, says so.
            assert_eq!(
                adapter.resolve("op-lost-response", reported),
                CommitOutcome::Committed
            );
            model.apply("op-lost-response", &writes);
        }
    }
    assert_rebuild_proof(&adapter, &model, "lost response resolved by readback");

    adapter.faults.drop_request_before_apply = true;
    let writes = [put("tags", "t3", b"green")];
    let reported = adapter.commit("op-lost-request", &writes, false).unwrap();
    match adapter.profile.commit_ambiguity() {
        CommitAmbiguity::Definitive => {
            assert_eq!(reported, CommitOutcome::Committed);
            model.apply("op-lost-request", &writes);
        }
        CommitAmbiguity::UnknownUntilReadback => {
            assert_eq!(reported, CommitOutcome::Unknown);
            // Readback proves the op absent from the journal:
            // NotCommitted, and the retry under the same stable
            // op ID is what journals it.
            assert_eq!(
                adapter.resolve("op-lost-request", reported),
                CommitOutcome::NotCommitted
            );
            assert!(!adapter.journal.contains_op("op-lost-request"));
            assert_rebuild_proof(&adapter, &model, "lost request absent from journal");
            let retried = adapter.commit("op-lost-request", &writes, false).unwrap();
            assert_eq!(retried, CommitOutcome::Committed);
            model.apply("op-lost-request", &writes);
        }
    }
    assert_rebuild_proof(&adapter, &model, "lost request retried");
}

#[test]
fn journal_rebuild_matches_live_state_at_every_epoch_for_every_declared_profile() {
    for profile in [redb_profile(), turso_profile()] {
        run_rebuild_script(profile);
    }
}

#[test]
fn rebuild_leg_covers_every_bindable_rust_profile() {
    // The #18871 binding point: a namespace may bind only a
    // profile in KNOWN_STORE_PROFILES. Every such profile with a
    // Rust StoreProfile declaration must appear in the rebuild
    // leg above; `indexeddb` is browser-owned (TypeScript suite),
    // as in conformance.rs's capability-report test.
    let mut covered: Vec<&str> = Vec::new();
    for &profile_id in KNOWN_STORE_PROFILES {
        match profile_id {
            "redb" => {
                assert_eq!(redb_profile().descriptor().resource_id, "redb");
                covered.push(profile_id);
            }
            "turso-libsql-http" => {
                assert_eq!(
                    turso_profile().descriptor().resource_id,
                    "turso-libsql-http"
                );
                covered.push(profile_id);
            }
            "indexeddb" => {
                // Browser-owned: no Rust StoreProfile exists for
                // it, and none may be faked here.
            }
            other => panic!(
                "KNOWN_STORE_PROFILES names {other}, which has no rebuild leg: \
                 a bindable profile without a rebuild proof must not ship (#18872)"
            ),
        }
    }
    assert_eq!(covered.len(), 2, "both Rust profiles carry a rebuild leg");
}

#[test]
fn refused_commit_journals_nothing() {
    // Turso without the interactive-transaction condition refuses
    // a whole-database commit before any side effect: no journal
    // entry, no blob, no live record — and the (empty) rebuild
    // proof still holds.
    let mut adapter = SimulatedAdapter::new(turso_profile());
    let writes = [put("groups", "g1", b"a"), put("tags", "t1", b"b")];
    let refused = adapter.commit("op-refused", &writes, false);
    assert!(matches!(refused, Err(PortError::Conditional { .. })));
    assert_eq!(adapter.journal.epoch(), 0);
    assert!(adapter.live.is_empty());
    assert!(adapter.blobs.blobs.is_empty());
    let model = ReferenceModel::default();
    assert_rebuild_proof(&adapter, &model, "refused commit");
}

#[test]
fn rebuild_fails_when_a_journal_blob_is_missing() {
    // The negative control for the proof's honesty: the rebuild
    // reads journal + blobs only, so removing a blob the journal
    // references must fail the proof, naming the epoch.
    let mut adapter = SimulatedAdapter::new(redb_profile());
    adapter
        .commit("op-1", &[put("groups", "g1", b"alpha")], false)
        .unwrap();
    let address = digest(b"alpha");
    adapter.blobs.blobs.remove(&address);
    assert_eq!(
        rebuild(&adapter.journal, &adapter.blobs),
        Err(RebuildError::MissingBlob { address, seq: 0 })
    );
}

#[test]
fn rebuild_fails_when_a_blob_byte_is_flipped() {
    // Slice 2, corruption case 1: a byte flipped inside a stored
    // blob. The blob is still present under the address the
    // journal names, but its bytes no longer hash to that
    // address — the rebuild must fail the proof as CorruptBlob,
    // naming the epoch, for every declared profile.
    for profile in [redb_profile(), turso_profile()] {
        let mut adapter = SimulatedAdapter::new(profile);
        adapter
            .commit("op-1", &[put("groups", "g1", b"alpha")], false)
            .unwrap();
        adapter
            .commit("op-2", &[put("groups", "g2", b"beta")], false)
            .unwrap();
        let address = digest(b"beta");
        let stored = adapter.blobs.blobs.get_mut(&address).unwrap();
        stored[0] ^= 0xff;
        assert_eq!(
            rebuild(&adapter.journal, &adapter.blobs),
            Err(RebuildError::CorruptBlob { address, seq: 1 })
        );
    }
}

#[test]
fn rebuild_proof_fails_when_a_journal_record_is_tampered() {
    // Slice 2, corruption case 2: a journal record rewritten to
    // name a different (present, well-formed) blob. The rebuild
    // itself runs — the tampered journal is internally
    // consistent — but the rebuilt state diverges from the live
    // state, so the proof (rebuilt == live == model, digest
    // included) fails. That divergence is exactly what the proof
    // exists to catch.
    let mut adapter = SimulatedAdapter::new(redb_profile());
    let mut model = ReferenceModel::default();
    let writes = [put("groups", "g1", b"alpha"), put("tags", "t1", b"red")];
    adapter.commit("op-1", &writes, true).unwrap();
    model.apply("op-1", &writes);
    assert_rebuild_proof(&adapter, &model, "before tamper");

    // Repoint the journal's first write at the second write's
    // blob: `g1` now rebuilds as `red` instead of `alpha`.
    let other = adapter.journal.entries[0].writes[1].value.clone();
    adapter.journal.entries[0].writes[0].value = other;
    let rebuilt = rebuild(&adapter.journal, &adapter.blobs).unwrap();
    assert_ne!(
        rebuilt, adapter.live,
        "tampered journal must not rebuild to the live state"
    );
    assert_ne!(
        state_digest(&rebuilt, adapter.journal.epoch()),
        state_digest(&adapter.live, adapter.journal.epoch()),
        "tampered journal must not rebuild to the live digest"
    );
}

// ----------------------------------------------------------------
// The real-redb-adapter exercise (the #18872 follow-on named by
// the scoping verdict 7370248020 and B-HN's resolution
// 7374517242): the redb profile against the real `redb` backend,
// on disk. Journal, blobs, and live state are three tables in one
// redb database file; a commit is ONE redb write transaction
// (blobs, journal entry, op-ID record, live writes, epoch —
// atomic, matching the profile's declared Definitive ambiguity
// and whole-database scope). The rebuild opens a FRESH database
// handle on the file and folds only the journal table plus the
// blob table, so the proof cannot consult the committing
// handle's memory: what is proven is what is on disk.
// ----------------------------------------------------------------

use redb::{ReadableDatabase as _, ReadableTable as _};

const REDB_JOURNAL: redb::TableDefinition<u64, &[u8]> = redb::TableDefinition::new("journal");
const REDB_BLOBS: redb::TableDefinition<&str, &[u8]> = redb::TableDefinition::new("blobs");
const REDB_LIVE: redb::TableDefinition<&str, &[u8]> = redb::TableDefinition::new("live");
const REDB_OPS: redb::TableDefinition<&str, u64> = redb::TableDefinition::new("ops");
const REDB_META: redb::TableDefinition<&str, u64> = redb::TableDefinition::new("meta");

/// Encode one journal entry: the writes, values as content
/// addresses only — the same record shape as the harness journal.
fn encode_journal_entry(writes: &[JournalWrite]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&(writes.len() as u32).to_le_bytes());
    for write in writes {
        out.extend_from_slice(&(write.namespace.len() as u32).to_le_bytes());
        out.extend_from_slice(write.namespace.as_bytes());
        out.extend_from_slice(&(write.id.len() as u32).to_le_bytes());
        out.extend_from_slice(write.id.as_bytes());
        match &write.value {
            Some(address) => {
                out.push(1);
                out.extend_from_slice(&(address.len() as u32).to_le_bytes());
                out.extend_from_slice(address.as_bytes());
            }
            None => out.push(0),
        }
    }
    out
}

fn take_u32(bytes: &[u8], cursor: &mut usize) -> usize {
    let value = u32::from_le_bytes(
        bytes[*cursor..*cursor + 4]
            .try_into()
            .expect("journal entry truncated"),
    ) as usize;
    *cursor += 4;
    value
}

fn take_str(bytes: &[u8], cursor: &mut usize) -> String {
    let len = take_u32(bytes, cursor);
    let text = String::from_utf8(bytes[*cursor..*cursor + len].to_vec())
        .expect("journal entry holds invalid UTF-8");
    *cursor += len;
    text
}

fn decode_journal_entry(bytes: &[u8]) -> Vec<JournalWrite> {
    let mut cursor = 0;
    let count = take_u32(bytes, &mut cursor);
    let mut writes = Vec::with_capacity(count);
    for _ in 0..count {
        let namespace = take_str(bytes, &mut cursor);
        let id = take_str(bytes, &mut cursor);
        let value = match bytes[cursor] {
            1 => {
                cursor += 1;
                Some(take_str(bytes, &mut cursor))
            }
            0 => {
                cursor += 1;
                None
            }
            other => panic!("journal entry holds unknown value tag {other}"),
        };
        writes.push(JournalWrite {
            namespace,
            id,
            value,
        });
    }
    writes
}

/// The live-state key in the redb live table: namespace and id
/// joined by NUL, the same separator the state digest uses.
fn live_key(namespace: &str, id: &str) -> String {
    format!("{namespace}\u{0}{id}")
}

/// The real redb adapter: the declared redb profile in front of
/// an on-disk redb database. Each commit opens the database,
/// runs one write transaction, and drops the handle, so no
/// state is carried in memory between operations.
struct RealRedbAdapter {
    profile: StoreProfile,
    _dir: tempfile::TempDir,
    path: std::path::PathBuf,
}

impl RealRedbAdapter {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("journal-rebuild.redb");
        Self {
            profile: redb_profile(),
            _dir: dir,
            path,
        }
    }

    fn commit(
        &self,
        op_id: &str,
        writes: &[Write],
        interactive: bool,
    ) -> Result<CommitOutcome, PortError> {
        // The profile's declared-scope check precedes any side
        // effect, exactly as on the simulated adapter.
        self.profile.check_commit(scope_of(writes), interactive)?;
        let db = redb::Database::create(&self.path).unwrap();
        let txn = db.begin_write().unwrap();
        {
            let mut ops = txn.open_table(REDB_OPS).unwrap();
            if ops.get(op_id).unwrap().is_some() {
                // Stable op ID already applied: exactly once. The
                // transaction is dropped uncommitted — nothing
                // about this re-commit reaches disk.
                return Ok(CommitOutcome::Committed);
            }
            let mut blobs = txn.open_table(REDB_BLOBS).unwrap();
            let mut journal_writes = Vec::with_capacity(writes.len());
            for write in writes {
                let address = write.value.as_ref().map(|value| {
                    let address = digest(value);
                    blobs.insert(address.as_str(), value.as_slice()).unwrap();
                    address
                });
                journal_writes.push(JournalWrite {
                    namespace: write.namespace.clone(),
                    id: write.id.clone(),
                    value: address,
                });
            }
            let mut meta = txn.open_table(REDB_META).unwrap();
            let seq = meta.get("epoch").unwrap().map_or(0, |value| value.value());
            let mut journal = txn.open_table(REDB_JOURNAL).unwrap();
            journal
                .insert(seq, encode_journal_entry(&journal_writes).as_slice())
                .unwrap();
            ops.insert(op_id, seq).unwrap();
            let mut live = txn.open_table(REDB_LIVE).unwrap();
            for write in writes {
                let key = live_key(&write.namespace, &write.id);
                match &write.value {
                    Some(value) => {
                        live.insert(key.as_str(), value.as_slice()).unwrap();
                    }
                    None => {
                        live.remove(key.as_str()).unwrap();
                    }
                }
            }
            meta.insert("epoch", seq + 1).unwrap();
        }
        txn.commit().unwrap();
        Ok(CommitOutcome::Committed)
    }

    fn epoch(&self) -> u64 {
        let db = redb::Database::create(&self.path).unwrap();
        let txn = db.begin_read().unwrap();
        let meta = txn.open_table(REDB_META).unwrap();
        meta.get("epoch").unwrap().map_or(0, |value| value.value())
    }
}

/// Live state read from a freshly opened handle on the file —
/// the disk's own record, not the committing handle's memory.
fn real_redb_live_state(path: &std::path::Path) -> State {
    use redb::ReadableTable;
    let db = redb::Database::create(path).unwrap();
    let txn = db.begin_read().unwrap();
    let live = txn.open_table(REDB_LIVE).unwrap();
    let mut state = State::new();
    for entry in live.iter().unwrap() {
        let (key, value) = entry.unwrap();
        let (namespace, id) = key
            .value()
            .split_once('\u{0}')
            .expect("live key holds no separator");
        state.insert(
            (namespace.to_string(), id.to_string()),
            value.value().to_vec(),
        );
    }
    state
}

/// Rebuild from a freshly opened handle on the file, folding
/// only the journal table and the blob table — the same proof
/// as `rebuild`, against the real backend's on-disk records.
fn real_redb_rebuild(path: &std::path::Path) -> Result<(State, u64), RebuildError> {
    use redb::ReadableTable;
    let db = redb::Database::create(path).unwrap();
    let txn = db.begin_read().unwrap();
    let journal = txn.open_table(REDB_JOURNAL).unwrap();
    let blobs = txn.open_table(REDB_BLOBS).unwrap();
    let mut state = State::new();
    let mut epoch = 0u64;
    for entry in journal.iter().unwrap() {
        let (seq, bytes) = entry.unwrap();
        let seq = seq.value();
        assert_eq!(seq, epoch, "journal epochs must be contiguous from 0");
        for write in decode_journal_entry(bytes.value()) {
            let key = (write.namespace.clone(), write.id.clone());
            match &write.value {
                Some(address) => {
                    let stored = blobs.get(address.as_str()).unwrap().ok_or_else(|| {
                        RebuildError::MissingBlob {
                            address: address.clone(),
                            seq,
                        }
                    })?;
                    let bytes = stored.value();
                    if digest(bytes) != *address {
                        return Err(RebuildError::CorruptBlob {
                            address: address.clone(),
                            seq,
                        });
                    }
                    state.insert(key, bytes.to_vec());
                }
                None => {
                    state.remove(&key);
                }
            }
        }
        epoch += 1;
    }
    Ok((state, epoch))
}

/// The rebuild proof for the real adapter: rebuilt-from-disk
/// equals live-on-disk equals the reference model, digests
/// included, at the journal's current epoch.
fn assert_real_redb_proof(adapter: &RealRedbAdapter, model: &ReferenceModel, step: &str) {
    let (rebuilt, epoch) = real_redb_rebuild(&adapter.path)
        .unwrap_or_else(|error| panic!("step {step}: real redb rebuild failed: {error:?}"));
    let live = real_redb_live_state(&adapter.path);
    assert_eq!(epoch, adapter.epoch(), "step {step}: epoch diverged");
    assert_eq!(
        rebuilt, live,
        "step {step}: rebuilt state diverged from the real adapter's live state"
    );
    assert_eq!(
        rebuilt, model.records,
        "step {step}: rebuilt state diverged from the reference model"
    );
    assert_eq!(
        state_digest(&rebuilt, epoch),
        state_digest(&live, epoch),
        "step {step}: rebuilt digest diverged at epoch {epoch}"
    );
}

#[test]
fn real_redb_adapter_rebuild_matches_live_state_at_every_epoch() {
    // The same deterministic op stream as the simulated leg,
    // committed through the real redb backend. The proof is
    // checked after every commit, from a fresh handle on the
    // database file.
    let adapter = RealRedbAdapter::new();
    let mut model = ReferenceModel::default();
    macro_rules! step {
        ($name:expr, $op:expr, $writes:expr, $interactive:expr) => {{
            let outcome = adapter
                .commit($op, $writes, $interactive)
                .unwrap_or_else(|error| panic!("step {}: unexpected refusal {error:?}", $name));
            assert_eq!(outcome, CommitOutcome::Committed, "step {}", $name);
            model.apply($op, $writes);
            assert_real_redb_proof(&adapter, &model, $name);
        }};
    }
    step!(
        "single put",
        "op-1",
        &[put("groups", "g1", b"alpha")],
        false
    );
    step!(
        "single-namespace batch",
        "op-2",
        &[put("groups", "g2", b"beta"), put("groups", "g3", b"gamma")],
        false
    );
    // Whole-database scope: redb declares it unconditionally,
    // and the real backend commits it as one transaction.
    step!(
        "cross-namespace batch",
        "op-3",
        &[put("groups", "g4", b"delta"), put("tags", "t1", b"red")],
        true
    );
    step!(
        "overwrite",
        "op-4",
        &[put("groups", "g1", b"alpha-2")],
        false
    );
    step!("delete", "op-5", &[delete("groups", "g2")], false);
    step!(
        "re-put after delete",
        "op-6",
        &[put("groups", "g2", b"beta-2")],
        false
    );
    // A re-committed stable op ID appends no journal entry on
    // the real backend either: epoch and proof unchanged.
    let epoch_before = adapter.epoch();
    step!(
        "duplicate op id",
        "op-3",
        &[put("groups", "g4", b"delta"), put("tags", "t1", b"red")],
        true
    );
    assert_eq!(
        adapter.epoch(),
        epoch_before,
        "duplicate op ID must not append a journal entry on the real backend"
    );
}

#[test]
fn real_redb_rebuild_fails_when_a_blob_byte_is_flipped_on_disk() {
    // Corruption case 1 against the real backend: flip a byte
    // inside a blob stored in the redb blob table. The rebuild
    // from a fresh handle must fail the proof as CorruptBlob,
    // naming the epoch whose journal entry references it.
    let adapter = RealRedbAdapter::new();
    adapter
        .commit("op-1", &[put("groups", "g1", b"alpha")], false)
        .unwrap();
    adapter
        .commit("op-2", &[put("groups", "g2", b"beta")], false)
        .unwrap();
    let address = digest(b"beta");
    let db = redb::Database::create(&adapter.path).unwrap();
    let txn = db.begin_write().unwrap();
    {
        let mut blobs = txn.open_table(REDB_BLOBS).unwrap();
        let mut corrupted = blobs
            .get(address.as_str())
            .unwrap()
            .unwrap()
            .value()
            .to_vec();
        corrupted[0] ^= 0xff;
        blobs
            .insert(address.as_str(), corrupted.as_slice())
            .unwrap();
    }
    txn.commit().unwrap();
    drop(db);
    assert_eq!(
        real_redb_rebuild(&adapter.path),
        Err(RebuildError::CorruptBlob { address, seq: 1 })
    );
}

#[test]
fn real_redb_rebuild_fails_when_a_blob_is_missing_on_disk() {
    // Corruption case 2 against the real backend: remove a blob
    // row the journal references. The rebuild must fail as
    // MissingBlob, naming the epoch — the negative control that
    // the real-backend proof reads journal + blobs only.
    let adapter = RealRedbAdapter::new();
    adapter
        .commit("op-1", &[put("groups", "g1", b"alpha")], false)
        .unwrap();
    let address = digest(b"alpha");
    let db = redb::Database::create(&adapter.path).unwrap();
    let txn = db.begin_write().unwrap();
    {
        let mut blobs = txn.open_table(REDB_BLOBS).unwrap();
        blobs.remove(address.as_str()).unwrap();
    }
    txn.commit().unwrap();
    drop(db);
    assert_eq!(
        real_redb_rebuild(&adapter.path),
        Err(RebuildError::MissingBlob { address, seq: 0 })
    );
}

#[test]
fn turso_live_state_mid_rebuild_is_defined_by_journal_readback() {
    // The `UnknownUntilReadback` accounting the scoping verdict
    // requires. For the turso profile there is no moment where a
    // commit's truth is its response: mid-rebuild, "live state"
    // for a commit whose response was lost is exactly the state
    // the journal resolves to by stable-ID readback. A dropped
    // response over an applied commit rebuilds as committed; a
    // dropped request rebuilds as absent. The response itself
    // decides nothing in either case.
    let mut adapter = SimulatedAdapter::new(turso_profile());

    adapter.faults.drop_response_after_apply = true;
    let writes = [put("tags", "t2", b"blue")];
    let reported = adapter.commit("op-lost-response", &writes, false).unwrap();
    assert_eq!(reported, CommitOutcome::Unknown);
    // The journal — not the lost response — is the live truth:
    // the op is journaled, and a rebuild already contains it.
    assert!(adapter.journal.contains_op("op-lost-response"));
    let rebuilt = rebuild(&adapter.journal, &adapter.blobs).unwrap();
    assert_eq!(
        rebuilt.get(&("tags".to_string(), "t2".to_string())),
        Some(&b"blue".to_vec()),
        "an applied commit under a lost response is live state mid-rebuild"
    );
    assert_eq!(
        adapter.resolve("op-lost-response", reported),
        CommitOutcome::Committed
    );

    adapter.faults.drop_request_before_apply = true;
    let writes = [put("tags", "t3", b"green")];
    let reported = adapter.commit("op-lost-request", &writes, false).unwrap();
    assert_eq!(reported, CommitOutcome::Unknown);
    // Same Unknown, opposite truth: nothing was journaled, so
    // the op is not live state mid-rebuild, and readback says
    // NotCommitted. Only the journal distinguishes the two.
    assert!(!adapter.journal.contains_op("op-lost-request"));
    let rebuilt = rebuild(&adapter.journal, &adapter.blobs).unwrap();
    assert!(!rebuilt.contains_key(&("tags".to_string(), "t3".to_string())));
    assert_eq!(
        adapter.resolve("op-lost-request", reported),
        CommitOutcome::NotCommitted
    );
}

/// A namespace definition binding `profile`, well-formed in
/// every other field, for the admission tests.
fn definition_binding(profile: &str) -> NamespaceDefinition {
    let token = |field: &'static str, text: &str| Token::new(field, text).unwrap();
    NamespaceDefinition {
        namespace: NamespaceId::new("conformance").unwrap(),
        core: CoreKind::Array,
        handler: token("handler", "core"),
        encoding_profile: token("encoding_profile", "encoding"),
        read_policy: token("read_policy", "read"),
        write_policy: token("write_policy", "write"),
        shorthand_policy: token("shorthand_policy", "shorthand"),
        schema_version: 1,
        store_profile: token("store_profile", profile),
    }
}

#[test]
fn admission_at_the_binding_point_accepts_exactly_the_proven_profiles() {
    // Slice 3, the admission wire. The binding point #18871
    // landed is `LocalRegistry::define`, which runs
    // `check_store_profile` before filing a definition. This
    // test wires the rebuild leg to that point: every profile
    // admission accepts is a profile this suite proves (the two
    // Rust profiles run the leg above; `indexeddb` is the one
    // browser-owned profile, proven by the TypeScript suite), and
    // a profile admission refuses is refused here, at define
    // time — rejected at admission, not at first use, per the
    // issue's acceptance sketch.
    let mut registry = LocalRegistry::new(RegistryId::server("conformance").unwrap());
    for profile_id in KNOWN_STORE_PROFILES {
        registry
            .define(definition_binding(profile_id))
            .unwrap_or_else(|error| {
                panic!("admission refused known profile {profile_id}: {error:?}")
            });
        // The admitted profile is filed under its binding.
        let filed = registry
            .resolve(&NamespaceId::new("conformance").unwrap())
            .unwrap();
        assert_eq!(filed.store_profile.as_str(), *profile_id);
        // Fresh registry per profile: the namespace name is the
        // same in every iteration.
        registry = LocalRegistry::new(RegistryId::server("conformance").unwrap());
    }

    // An engine nobody declared is refused at admission, with
    // the typed error, before any definition is filed.
    let refused = registry.define(definition_binding("not-a-profile"));
    assert!(
        matches!(
            refused,
            Err(NamespaceError::UnknownStoreProfile { ref profile }) if profile == "not-a-profile"
        ),
        "unknown profile must be refused at admission, got {refused:?}"
    );
    assert!(
        registry
            .resolve(&NamespaceId::new("conformance").unwrap())
            .is_err(),
        "a refused definition must not be filed"
    );
}

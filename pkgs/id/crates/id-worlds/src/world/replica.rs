//! Read-only world service over a verified replica journal (F12.13 phase 4).
//!
//! The durable receiver ([`super::replication_receiver`]) persists and
//! verifies the signed stream; this module serves from it. Opening a replica
//! is non-mutating: the verified journal bytes are parsed and restored with
//! [`WorldCore::restore_replica`] (presence-preserving, no header bumps, no
//! torn-tail repair), directory facts arrive through
//! [`Directory::replica_facts_for`], and the actor spawns with
//! [`WorldHandle::spawn_read_only`], so every local mutation and program
//! side effect is refused while spectator reads serve over the existing
//! world session protocol.
//!
//! What phase 4 deliberately did not do (phase 5 owns it): the operator
//! CLI/configuration that fetches the stream into a replica directory,
//! and the resilience exercises. The directory facts and active module
//! bytes now arrive with the stream itself: signed Directory/Module
//! sidecar frames inside each snapshot batch, installed by the durable
//! receiver at the batch's verified cursor (phase 5, task 15853). The offline-admission
//! policy choice for NEW spectators after a writer outage (design §8) is
//! settled: policy B — a writer-signed admission lease — was adopted by
//! the ruling on #806, and the lease primitive now lives in
//! [`super::admission_lease`]. Until the session-admission path checks
//! that lease, behavior here is unchanged: a replica serves whoever its
//! verified journal already authorizes; it never admits anyone the
//! journal does not know.
//!
//! ## Scope decision for hosted read replicas (#20628)
//!
//! Decided (2026-12-07, lane 2312-LH): a read-serving replica of a
//! *world* IS in scope — replication does not stay backup-only. The
//! v2 Q3 custody work (#13747) settled replication of world
//! *segments* as a backup mechanism and explicitly left world-level
//! read serving open; this module is the answer that landed with
//! F12.13 phases 4–5 (#806): a replica restores the verified journal
//! and serves spectator reads over the existing world session
//! protocol while refusing every mutation, so p2p and hosted
//! behaviour stay identical (phase-14 principles, #1240). The
//! promotion question is likewise decided (lane 2312-LN, PR #20651):
//! a replica is never promoted — recovery after host loss is a new
//! writer restore. For hosted placement see [`crate::host_replica`];
//! [`ReplicaStatus`] and [`ReplicaStaleness`] surface a replica's exact
//! [`ReplicaCursor`], structural [`PromotionPolicy::NeverPromote`]
//! posture, and deterministic lag against a [`WriterHead`] directly on
//! [`WorldHandle`] so members and operators always know what prefix they
//! are reading.
//! What #20628 still owns after these decisions:
//! hosted-side placement of replicas. The staleness contract is
//! surfaced (lane 4, 2026-12-09): every snapshot a replica serves
//! carries [`ReplicaFreshness`], so a member learns it is reading a
//! replica from its join answer, not from a refused mutation.
//!
//! ## Staleness contract (#20628)
//!
//! A replica advertises exactly one freshness fact: the last world
//! sequence it verified. That figure is exact, never an estimate. A
//! replica restored from a verified journal prefix stands at that prefix
//! and nothing past it until it is reopened at a newer cursor, because
//! every local mutation is refused. What a replica cannot know is how
//! far the writer has moved since, so it claims nothing about lag: a
//! member that needs the live head reconnects to the writer. A writer's
//! snapshot carries no freshness field at all (`replica` is omitted from
//! the wire), so the field's presence alone says "served by a replica".

use std::collections::BTreeSet;
use std::fmt;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use super::{
    JournalEntry, MAX_JOURNAL_VERSION, RestoredProgram, WorldCore, WorldEvent, WorldHandle,
    WorldLimits, WorldProgram,
};

/// Structural promotion policy advertised by every read replica (#20628 Q3).
///
/// A replica is never promoted in place; recovery after host loss is always
/// an explicit new-writer restore.
pub const PROMOTION_POLICY_NEVER_PROMOTE: &str = "never_promote";

/// Structural promotion posture of a read-only replica (#20628 Q3).
///
/// This single-variant enum guarantees that only `"never_promote"` can ever
/// be constructed or deserialized; any other wire string fails closed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PromotionPolicy {
    /// Replicas are structurally read-only and never promoted in place.
    #[default]
    NeverPromote,
}

impl PromotionPolicy {
    /// Canonical wire value (`"never_promote"`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        PROMOTION_POLICY_NEVER_PROMOTE
    }
}

impl fmt::Display for PromotionPolicy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A replica journal restored and ready to serve: the admission-checked
/// core, the program the journal says was running, and the inputs to replay
/// through a fresh program instance before serving.
#[derive(Debug)]
pub struct ReplicaRestore {
    /// Capabilities, sequence and events rebuilt from the verified journal,
    /// with the replica directory facts installed.
    pub core: WorldCore,
    /// The last installed program, if any.
    pub program: Option<RestoredProgram>,
    /// Inputs committed after the install or checkpoint, in order, to replay
    /// through a fresh program instance.
    pub replay: Vec<WorldEvent>,
    /// Participant IDs present at the verified journal cursor; preserved
    /// as actor session state without replaying synthetic leaves.
    pub presence: std::collections::BTreeMap<u64, u64>,
    /// Where the verified journal stands.
    pub cursor: ReplicaCursor,
}

/// The staleness contract a replica advertises on every snapshot it
/// serves (#20628). See the module docs: the sequence is exact, and the
/// replica claims nothing about how far the writer has moved since.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct ReplicaFreshness {
    /// The last world sequence this replica verified and serves from.
    pub verified_through_sequence: u64,
}

/// Recomputed position of a verified replica journal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplicaCursor {
    /// Journal entries restored, including the `Created` header.
    pub entries: u64,
    /// Last committed world sequence.
    pub sequence: u64,
    /// Journal header version the replica stands at.
    pub header_version: u32,
}

/// Known position of the single authoritative writer, used to evaluate
/// replica staleness and lag (#20628 Q2).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WriterHead {
    /// Total journal entries at the writer head (including the `Created` header).
    pub entries: u64,
    /// Last committed world event sequence at the writer head, if known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sequence: Option<u64>,
    /// Canonical lowercase hex BLAKE3 digest of the writer's journal bytes, if known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub journal_digest: Option<String>,
}

impl WriterHead {
    /// Construct a writer head from an entry count and optional committed sequence.
    #[must_use]
    pub const fn new(entries: u64, sequence: Option<u64>) -> Self {
        Self {
            entries,
            sequence,
            journal_digest: None,
        }
    }

    /// Construct a writer head from a [`ReplicaCursor`] inspected from the writer's journal.
    #[must_use]
    pub const fn from_cursor(cursor: ReplicaCursor) -> Self {
        Self {
            entries: cursor.entries,
            sequence: Some(cursor.sequence),
            journal_digest: None,
        }
    }

    /// Attach the writer's lowercase hex BLAKE3 journal digest for divergence detection.
    #[must_use]
    pub fn with_journal_digest(mut self, digest: impl Into<String>) -> Self {
        self.journal_digest = Some(digest.into());
        self
    }
}

/// Deterministic classification of a replica cursor against a known [`WriterHead`] (#20628 Q2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReplicaLagState {
    /// Replica cursor matches the known writer head (and digests agree when both are present).
    CaughtUp,
    /// Replica stands strictly behind the known writer head (`replica.entries < writer.entries`
    /// with a consistent sequence).
    Behind,
    /// Replica entry count is ahead of the writer head (including `writer_entries == 0` when
    /// `replica.entries > 0`), or digests disagree at an equal cursor.
    AheadOrDiverged,
    /// Replica sequence disagrees with the writer head in an order-breaking way:
    /// same entry count with different sequence, fewer entries with higher sequence,
    /// or more entries with lower sequence.
    SequenceDiverged,
}

impl ReplicaLagState {
    /// Canonical `snake_case` representation.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::CaughtUp => "caught_up",
            Self::Behind => "behind",
            Self::AheadOrDiverged => "ahead_or_diverged",
            Self::SequenceDiverged => "sequence_diverged",
        }
    }
}

impl fmt::Display for ReplicaLagState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Deterministic lag calculation between a [`ReplicaCursor`] and a known [`WriterHead`] (#20628 Q2).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplicaLag {
    /// Lag / divergence classification.
    pub state: ReplicaLagState,
    /// Writer head entry count.
    pub writer_entries: u64,
    /// Writer head committed sequence, if known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub writer_sequence: Option<u64>,
    /// Entries the replica is behind (`writer_entries.saturating_sub(replica.entries)`).
    pub lag_entries: u64,
    /// Entries the replica is ahead (`replica.entries.saturating_sub(writer_entries)`).
    pub ahead_entries: u64,
    /// Committed sequences the replica is behind (`writer_sequence - replica.sequence`),
    /// `Some` when `writer_sequence` is known and `writer_sequence >= replica.sequence`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub behind_sequence: Option<u64>,
}

/// Self-describing watermark and never-promote contract carried on a read-only
/// replica [`WorldHandle`] (#20628 Q2/Q3).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplicaStatus {
    /// Verified world ID from the journal `Created` header.
    pub world_id: String,
    /// Exact verified journal cursor (`entries`, `sequence`, `header_version` flattened in JSON).
    #[serde(flatten)]
    pub cursor: ReplicaCursor,
    /// Always `true`; marks this handle/report unconditionally as a read-only replica.
    pub is_replica: bool,
    /// Structural promotion policy, always [`PromotionPolicy::NeverPromote`] (`"never_promote"`).
    pub promotion_policy: PromotionPolicy,
    /// Lowercase hex Ed25519 verifying key the replica was cryptographically verified against, if pinned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_key_hex: Option<String>,
    /// Unix timestamp (seconds) when the replica snapshot or prefix was verified, if recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verified_at_unix_secs: Option<u64>,
    /// Canonical lowercase hex BLAKE3 digest of the verified `journal.jsonl` bytes, if known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub journal_digest: Option<String>,
}

impl ReplicaStatus {
    /// Construct a valid replica status for `world_id` at `cursor`.
    #[must_use]
    pub fn new(world_id: impl Into<String>, cursor: ReplicaCursor) -> Self {
        Self {
            world_id: world_id.into(),
            cursor,
            is_replica: true,
            promotion_policy: PromotionPolicy::NeverPromote,
            source_key_hex: None,
            verified_at_unix_secs: None,
            journal_digest: None,
        }
    }

    /// Attach the pinned Ed25519 source verifying key (64 lowercase hex digits).
    #[must_use]
    pub fn with_source_key_hex(mut self, source_key_hex: impl Into<String>) -> Self {
        self.source_key_hex = Some(source_key_hex.into());
        self
    }

    /// Attach the Unix timestamp (seconds) when this replica state was verified.
    #[must_use]
    pub const fn with_verified_at_unix_secs(mut self, verified_at_unix_secs: u64) -> Self {
        self.verified_at_unix_secs = Some(verified_at_unix_secs);
        self
    }

    /// Attach the canonical lowercase hex BLAKE3 digest of the verified `journal.jsonl`.
    #[must_use]
    pub fn with_journal_digest(mut self, journal_digest: impl Into<String>) -> Self {
        self.journal_digest = Some(journal_digest.into());
        self
    }

    /// Validate structural replica invariants fail-closed.
    ///
    /// # Errors
    ///
    /// Fails if `world_id` is empty, `is_replica` is `false`, `cursor` has zero
    /// entries or an unsupported header version, or `source_key_hex` /
    /// `journal_digest` is present but not 64 lowercase hex characters.
    pub fn validate(&self) -> Result<()> {
        anyhow::ensure!(
            !self.world_id.is_empty(),
            "replica status world_id must not be empty"
        );
        anyhow::ensure!(
            self.is_replica,
            "replica status must advertise is_replica == true"
        );
        anyhow::ensure!(
            self.promotion_policy == PromotionPolicy::NeverPromote,
            "replica status must advertise promotion_policy == never_promote"
        );
        anyhow::ensure!(
            self.cursor.entries >= 1,
            "replica cursor entries must be >= 1"
        );
        anyhow::ensure!(
            self.cursor.header_version >= 1 && self.cursor.header_version <= MAX_JOURNAL_VERSION,
            "replica cursor header_version {} is unsupported",
            self.cursor.header_version
        );
        if let Some(ref key_hex) = self.source_key_hex {
            anyhow::ensure!(
                is_lower_hex_64(key_hex),
                "replica source_key_hex must be 64 lowercase hex digits"
            );
        }
        if let Some(ref digest) = self.journal_digest {
            anyhow::ensure!(
                is_lower_hex_64(digest),
                "replica journal_digest must be 64 lowercase hex digits"
            );
        }
        Ok(())
    }

    /// Compute deterministic lag between this replica and `writer_head` without underflow.
    #[must_use]
    pub fn compute_lag(&self, writer_head: &WriterHead) -> ReplicaLag {
        compute_replica_lag(self.cursor, self.journal_digest.as_deref(), writer_head)
    }

    /// Build a [`ReplicaStaleness`] snapshot evaluating this replica against `writer_head`.
    #[must_use]
    pub fn staleness_against(
        &self,
        writer_head: impl std::borrow::Borrow<WriterHead>,
    ) -> ReplicaStaleness {
        let lag = self.compute_lag(writer_head.borrow());
        ReplicaStaleness {
            status: self.clone(),
            lag: Some(lag),
        }
    }
}

/// Watermark status paired with an optional deterministic lag report against
/// a known [`WriterHead`] (#20628 Q2).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplicaStaleness {
    /// Verified replica watermark and never-promote posture.
    #[serde(flatten)]
    pub status: ReplicaStatus,
    /// Deterministic lag against a known writer head, or `None` when evaluated offline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lag: Option<ReplicaLag>,
}

fn is_lower_hex_64(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn compute_replica_lag(
    cursor: ReplicaCursor,
    replica_digest: Option<&str>,
    writer: &WriterHead,
) -> ReplicaLag {
    let lag_entries = writer.entries.saturating_sub(cursor.entries);
    let ahead_entries = cursor.entries.saturating_sub(writer.entries);
    let behind_sequence = writer
        .sequence
        .and_then(|ws| ws.checked_sub(cursor.sequence));
    let digest_mismatch =
        matches!((replica_digest, writer.journal_digest.as_deref()), (Some(r), Some(w)) if r != w);
    let state = match cursor.entries.cmp(&writer.entries) {
        std::cmp::Ordering::Equal => {
            if writer.sequence.is_some_and(|ws| ws != cursor.sequence) {
                ReplicaLagState::SequenceDiverged
            } else if digest_mismatch {
                ReplicaLagState::AheadOrDiverged
            } else {
                ReplicaLagState::CaughtUp
            }
        }
        std::cmp::Ordering::Less => {
            if writer.sequence.is_some_and(|ws| cursor.sequence > ws) {
                ReplicaLagState::SequenceDiverged
            } else {
                ReplicaLagState::Behind
            }
        }
        std::cmp::Ordering::Greater => {
            if writer.sequence.is_some_and(|ws| cursor.sequence < ws) {
                ReplicaLagState::SequenceDiverged
            } else {
                ReplicaLagState::AheadOrDiverged
            }
        }
    };
    ReplicaLag {
        state,
        writer_entries: writer.entries,
        writer_sequence: writer.sequence,
        lag_entries,
        ahead_entries,
        behind_sequence,
    }
}

/// Inspect the exact [`ReplicaCursor`] of verified journal bytes without
/// opening a directory or spawning an actor (#20628 Q2).
///
/// Uses [`parse_replica_journal`] and enforces the same checkpoint and
/// committed-sequence monotonicity rules as [`WorldCore::restore_replica`].
///
/// # Errors
///
/// Fails when `journal_bytes` is corrupt, names another world, carries an
/// unsupported header version, places a checkpoint after a committed event,
/// or has non-contiguous event sequences.
pub fn inspect_replica_cursor(world_id: &str, journal_bytes: &[u8]) -> Result<ReplicaCursor> {
    let entries = parse_replica_journal(journal_bytes, world_id)?;
    let header_version = match entries.first() {
        Some(JournalEntry::Created { version, .. }) => *version,
        _ => anyhow::bail!("replica journal is corrupt: missing Created header"),
    };
    let mut sequence: u64 = 0;
    let mut saw_commit = false;
    for entry in entries.iter().skip(1) {
        match entry {
            JournalEntry::Checkpoint {
                sequence: checkpoint_seq,
                events,
                ..
            } => {
                anyhow::ensure!(
                    sequence == 0 && !saw_commit,
                    "replica journal is corrupt: checkpoint does not come first"
                );
                anyhow::ensure!(
                    events
                        .last()
                        .is_none_or(|last| last.sequence == *checkpoint_seq)
                        && events
                            .windows(2)
                            .all(|pair| pair[0].sequence.checked_add(1) == Some(pair[1].sequence)),
                    "replica journal is corrupt: checkpoint events are out of order"
                );
                sequence = *checkpoint_seq;
            }
            JournalEntry::Committed { event } => {
                anyhow::ensure!(
                    sequence.checked_add(1) == Some(event.sequence),
                    "replica journal is corrupt: sequence jumps from {sequence} to {}",
                    event.sequence
                );
                sequence = event.sequence;
                saw_commit = true;
            }
            _ => {}
        }
    }
    Ok(ReplicaCursor {
        entries: entries.len() as u64,
        sequence,
        header_version,
    })
}

/// Restore a replica from already-verified journal bytes: parse them with
/// the same admission rules the receiver enforces (complete lines, this
/// world's `Created` header at a supported version, no second header),
/// restore presence-preserving, and install the directory facts for
/// `subjects` (every account appearing in the journal's capability chains;
/// see [`crate::directory::Directory::replica_facts_for`]).
///
/// # Errors
///
/// Fails when the bytes are not a well-formed replica journal for
/// `world_id` or the directory facts do not apply. A bad journal is
/// refused, never partially applied; nothing is written anywhere.
pub fn restore_replica_journal(
    world_id: &str,
    limits: WorldLimits,
    journal_bytes: &[u8],
    directory: &crate::directory::Directory,
    subjects: &BTreeSet<String>,
) -> Result<ReplicaRestore> {
    restore_replica_journal_with_runtime(
        world_id,
        limits,
        crate::world_limits::RuntimeLimits::default(),
        journal_bytes,
        directory,
        subjects,
    )
}

/// As [`restore_replica_journal`], resolving the journal's per-world memory
/// request against the current server runtime ceilings.
pub fn restore_replica_journal_with_runtime(
    world_id: &str,
    limits: WorldLimits,
    runtime: crate::world_limits::RuntimeLimits,
    journal_bytes: &[u8],
    directory: &crate::directory::Directory,
    subjects: &BTreeSet<String>,
) -> Result<ReplicaRestore> {
    let entries = parse_replica_journal(journal_bytes, world_id)?;
    restore_replica_entries_with_runtime(world_id, limits, runtime, entries, directory, subjects)
}

/// Parse and validate verified replica journal bytes: complete entry lines
/// only, this world's `Created` header at a supported version first, and no
/// second header. Mirrors the admission in [`super::replication_receiver`]
/// so serving never reads back what the receiver would refuse at open.
pub fn parse_replica_journal(bytes: &[u8], world_id: &str) -> Result<Vec<JournalEntry>> {
    let corrupt = |reason: &str| anyhow::anyhow!("replica journal is corrupt: {reason}");
    if bytes.is_empty() {
        return Err(corrupt("journal is empty"));
    }
    if !bytes.ends_with(b"\n") {
        return Err(corrupt("journal does not end at an entry boundary"));
    }
    let mut entries = Vec::new();
    for line in bytes.split_inclusive(|byte| *byte == b'\n') {
        let entry: JournalEntry = id_core::json_unique::from_slice_without_duplicate_keys(line)
            .map_err(|_| corrupt("a journal line does not decode"))?;
        match (entries.is_empty(), &entry) {
            (
                true,
                JournalEntry::Created {
                    world_id: header_world,
                    version,
                },
            ) => {
                if header_world != world_id {
                    return Err(corrupt("journal header names a different world"));
                }
                if *version == 0 || *version > MAX_JOURNAL_VERSION {
                    return Err(corrupt("journal header version is not supported"));
                }
            }
            (true, _) => return Err(corrupt("journal does not start with its Created header")),
            (false, JournalEntry::Created { .. }) => {
                return Err(corrupt("journal carries a second Created header"));
            }
            (false, _) => {}
        }
        entries.push(entry);
    }
    Ok(entries)
}

/// Restore a replica from already-parsed entries. Shared by the in-memory
/// open and the durable [`crate::world_store::open_replica`].
pub fn restore_replica_entries(
    world_id: &str,
    limits: WorldLimits,
    entries: Vec<JournalEntry>,
    directory: &crate::directory::Directory,
    subjects: &BTreeSet<String>,
) -> Result<ReplicaRestore> {
    restore_replica_entries_with_runtime(
        world_id,
        limits,
        crate::world_limits::RuntimeLimits::default(),
        entries,
        directory,
        subjects,
    )
}

/// As [`restore_replica_entries`], resolving persisted resource requests
/// against the current server runtime ceilings.
pub fn restore_replica_entries_with_runtime(
    world_id: &str,
    limits: WorldLimits,
    runtime: crate::world_limits::RuntimeLimits,
    entries: Vec<JournalEntry>,
    directory: &crate::directory::Directory,
    subjects: &BTreeSet<String>,
) -> Result<ReplicaRestore> {
    let header_version = match entries.first() {
        Some(JournalEntry::Created { version, .. }) => *version,
        _ => anyhow::bail!("replica journal is corrupt: missing Created header"),
    };
    // Presence-preserving: the verified journal replays exactly; no
    // synthetic presence-off events are fed into the program.
    let entry_count = entries.len();
    let mut restored = WorldCore::restore_replica_with_runtime(world_id, limits, runtime, entries)?;
    let facts = directory.replica_facts_for(subjects)?;
    for fact in facts {
        restored
            .core
            .directory_mut()
            .apply_replica_fact(&fact)
            .with_context(|| format!("replica directory fact {fact:?} is refused"))?;
    }
    Ok(ReplicaRestore {
        cursor: ReplicaCursor {
            entries: entry_count as u64,
            sequence: restored.core.current_sequence(),
            header_version,
        },
        core: restored.core,
        program: restored.program,
        replay: restored.replay,
        presence: restored.presence,
    })
}

/// Serve a restored replica: replay the journal's inputs through `program`
/// (exactly like the writer's restore path), then spawn the read-only
/// actor. Spectator reads serve from the restored state; every local
/// mutation and program side effect is refused.
///
/// Promotion posture (#20628, decided): a replica is NEVER promoted to
/// writer — not in place, not by a flag flip, not as an automatic
/// failover. The posture is structural, not a policy check: the serving
/// handle's read-only mode is fixed at spawn
/// ([`WorldHandle::spawn_read_only`]), the replica actor carries no
/// journal to append to, and its core is restored in replica mode
/// ([`WorldCore::restore_replica`]), so no code path in this module can
/// turn a serving replica into a writer. After host loss, recovery is a
/// NEW writer incarnation, not a promotion: the operator explicitly
/// stops the replica (and confirms the old writer is down — that
/// operator action is the fencing), then restores the same verified
/// journal bytes through the writer restore path
/// ([`WorldCore::restore`], which restores without replica mode) and
/// spawns a fresh writer actor. The single-writer invariant therefore
/// never depends on a replica changing its mind: at every instant a
/// world has at most one writer incarnation, and a replica is never it.
///
/// # Errors
///
/// Fails when the program rejects a replayed input. The journal is left
/// untouched; the replica simply does not open.
pub fn serve_replica(
    restored: ReplicaRestore,
    program: Box<dyn WorldProgram>,
) -> Result<(WorldHandle, ReplicaCursor)> {
    serve_replica_with_admission(restored, program, None)
}

/// As [`serve_replica`], with a policy-B admission gate (F12.13
/// phase 5): before the replica admits a spectator who was not
/// present at the verified cursor — at participant lookup, scope
/// authorization, or snapshot — the actor checks
/// [`super::ReplicaAdmissionGate::admit`] at the current time, so an
/// expired or absent lease stops NEW admissions until resync while
/// existing sessions and read serving continue unaffected. Build the
/// gate from the restore's presence keys, the pinned source the
/// journal was verified against, and the lease the writer issued.
pub fn serve_replica_with_admission(
    restored: ReplicaRestore,
    program: Box<dyn WorldProgram>,
    admission_gate: Option<super::ReplicaAdmissionGate>,
) -> Result<(WorldHandle, ReplicaCursor)> {
    let status = ReplicaStatus::new(restored.core.world_id(), restored.cursor);
    serve_replica_with_status(restored, program, admission_gate, status)
}

/// As [`serve_replica_with_admission`], attaching caller-supplied verified
/// provenance (`source_key_hex`, `verified_at_unix_secs`, `journal_digest`)
/// onto the returned read-only [`WorldHandle`] (#20628 Q2).
///
/// # Errors
///
/// Fails if `status` fails [`ReplicaStatus::validate`], disagrees with
/// `restored`'s `world_id` or [`ReplicaCursor`], or if replay/spawn fails.
pub fn serve_replica_with_status(
    restored: ReplicaRestore,
    mut program: Box<dyn WorldProgram + 'static>,
    admission_gate: Option<super::ReplicaAdmissionGate>,
    status: ReplicaStatus,
) -> Result<(WorldHandle, ReplicaCursor)> {
    status.validate()?;
    anyhow::ensure!(
        status.world_id == restored.core.world_id(),
        "replica status world_id {:?} does not match restored world {:?}",
        status.world_id,
        restored.core.world_id()
    );
    anyhow::ensure!(
        status.cursor == restored.cursor,
        "replica status cursor {:?} does not match restored cursor {:?}",
        status.cursor,
        restored.cursor
    );
    anyhow::ensure!(
        restored
            .program
            .as_ref()
            .is_none_or(|spec| spec.snapshot.is_none()),
        "replica journal has a checkpoint snapshot; restore the snapshot before serving"
    );
    for event in &restored.replay {
        program.update(event).with_context(|| {
            format!("replica program rejected replayed input {}", event.sequence)
        })?;
    }
    let cursor = restored.cursor;
    let handle = WorldHandle::spawn_read_only_with_admission(
        restored.core,
        program,
        restored.presence,
        admission_gate,
    )?
    .with_replica_status(status)?;
    Ok((handle, cursor))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    use super::*;
    use crate::directory::Actor;
    use crate::world::{
        CapabilityBounds, JournalEntry, WorldEvent, WorldEventKind, WorldScopes, journal_entry_line,
    };

    struct ReplicaProgram {
        updates: Arc<AtomicUsize>,
        online: bool,
    }

    impl WorldProgram for ReplicaProgram {
        fn update(&mut self, event: &WorldEvent) -> Result<()> {
            self.updates.fetch_add(1, Ordering::SeqCst);
            if let WorldEventKind::System { event } = &event.kind {
                let event: serde_json::Value = serde_json::from_str(event)?;
                if event["cap"] == "players" && event["event"] == "joined" {
                    self.online = true;
                } else if event["cap"] == "players" && event["event"] == "left" {
                    self.online = false;
                }
            }
            Ok(())
        }

        fn records(&mut self) -> Result<Option<String>> {
            Ok(Some(serde_json::json!({"online": self.online}).to_string()))
        }
    }

    fn program(updates: Arc<AtomicUsize>) -> Box<dyn WorldProgram> {
        Box::new(ReplicaProgram {
            updates,
            online: false,
        })
    }

    fn journal(entries: &[JournalEntry]) -> Vec<u8> {
        entries.iter().flat_map(journal_entry_line).collect()
    }

    #[tokio::test]
    async fn friend_delegated_spectator_serves_offline_and_replica_is_hard_read_only() {
        let world_id = "replica-friend-test";
        let mut source = WorldCore::new(world_id, WorldLimits::default()).unwrap();
        let (ann_credential, _) = source.directory_mut().sign_up("Ann").unwrap();
        let ann = source.directory().account_for(&ann_credential).unwrap();
        let (bo_credential, _) = source.directory_mut().sign_up("Bo").unwrap();
        let bo = source.directory().account_for(&bo_credential).unwrap();
        source
            .directory_mut()
            .verify_account(Actor::Server, &ann)
            .unwrap();
        source
            .directory_mut()
            .request_friend(&ann_credential, &bo, world_id, 1)
            .unwrap();
        source
            .directory_mut()
            .accept_friend(&bo_credential, &ann, world_id, 2)
            .unwrap();

        let (owner, owner_token) = source
            .issue_for_account(
                &ann_credential,
                WorldScopes::ALL,
                CapabilityBounds::default(),
                "Ann",
            )
            .unwrap();
        let (spectator, spectator_token) = source
            .delegate_to_friend(
                &owner_token,
                &bo,
                WorldScopes::JOIN,
                CapabilityBounds::default(),
                "Bo spectator",
            )
            .unwrap();
        // Staleness contract (#20628): a writer's snapshot carries no
        // freshness field, not even an empty one.
        let writer_snapshot = source.snapshot(&owner_token).unwrap();
        assert_eq!(writer_snapshot.replica, None);
        assert!(
            !serde_json::to_value(&writer_snapshot)
                .unwrap()
                .as_object()
                .unwrap()
                .contains_key("replica")
        );
        let source_directory = source.directory().clone();
        let entries = vec![
            JournalEntry::Created {
                world_id: world_id.to_owned(),
                version: super::super::MAX_JOURNAL_VERSION,
            },
            source.issued_entry(owner.id).unwrap(),
            source.issued_entry(spectator.id).unwrap(),
            // The last verified journal cursor records a participant online.
            // Replica restore must not feed a synthetic leave to its program.
            JournalEntry::System {
                event: WorldEvent {
                    sequence: 0,
                    participant_id: 0,
                    kind: WorldEventKind::System {
                        event: serde_json::json!({
                            "cap": "players",
                            "event": "joined",
                            "participant": {"id": spectator.id, "name": "Bo spectator"}
                        })
                        .to_string(),
                    },
                },
            },
        ];
        let journal_bytes = journal(&entries);
        let subjects = BTreeSet::from([ann, bo]);
        // No world handle, writer actor, or network contact exists beyond
        // this point; only the verified journal and copied directory facts.
        drop(source);

        let restored = restore_replica_journal(
            world_id,
            WorldLimits::default(),
            &journal_bytes,
            &source_directory,
            &subjects,
        )
        .unwrap();
        assert_eq!(restored.presence.get(&spectator.id), Some(&1));
        let updates = Arc::new(AtomicUsize::new(0));
        let (replica, cursor) = serve_replica(restored, program(Arc::clone(&updates))).unwrap();
        assert!(replica.is_read_only());
        assert_eq!(cursor.sequence, 0);
        assert_eq!(updates.load(Ordering::SeqCst), 1);
        assert_eq!(replica.records().1["online"], true);

        let snapshot = replica.snapshot(spectator_token.clone()).await.unwrap();
        assert_eq!(snapshot.current_sequence, 0);
        // Staleness contract (#20628): the member learns from its join
        // answer that a replica serves it, and exactly how far it verified.
        assert_eq!(
            snapshot.replica,
            Some(ReplicaFreshness {
                verified_through_sequence: cursor.sequence,
            })
        );
        assert_eq!(
            serde_json::to_value(&snapshot).unwrap()["replica"],
            serde_json::json!({ "verified_through_sequence": 0 })
        );
        assert_eq!(snapshot.events, [] as [WorldEvent; 0]);
        assert!(
            replica
                .chat(spectator_token.clone(), "must not commit")
                .await
                .is_err(),
            "replica refuses chat even if a bearer token has wider source scopes"
        );
        assert!(
            replica
                .input(spectator_token, b"must not run".to_vec())
                .await
                .is_err(),
            "replica refuses program inputs before running the program"
        );
        assert_eq!(replica.records().1["online"], true);
        assert_eq!(updates.load(Ordering::SeqCst), 1);
        assert!(replica.subscribe().try_recv().is_err());
        replica.shutdown().await.unwrap();
    }

    /// Admission fixture: Bo was present at the verified cursor (the
    /// journal records the join), Cy holds a journal-issued JOIN
    /// capability but was never present — the NEW spectator of the
    /// policy-B ruling.
    struct AdmissionFixture {
        restored: ReplicaRestore,
        present_token: crate::world::JoinCapability,
        present_id: u64,
        new_token: crate::world::JoinCapability,
        new_id: u64,
    }

    fn admission_fixture(world_id: &str) -> AdmissionFixture {
        let mut source = WorldCore::new(world_id, WorldLimits::default()).unwrap();
        let (ann_credential, _) = source.directory_mut().sign_up("Ann").unwrap();
        let (bo_credential, _) = source.directory_mut().sign_up("Bo").unwrap();
        let bo_account = source.directory().account_for(&bo_credential).unwrap();
        let (cy_credential, _) = source.directory_mut().sign_up("Cy").unwrap();
        let cy_account = source.directory().account_for(&cy_credential).unwrap();
        let ann_account = source.directory().account_for(&ann_credential).unwrap();
        for account in [&ann_account, &bo_account, &cy_account] {
            source
                .directory_mut()
                .verify_account(Actor::Server, account)
                .unwrap();
        }
        let (owner, _owner_token) = source
            .issue_for_account(
                &ann_credential,
                WorldScopes::ALL,
                CapabilityBounds::default(),
                "Ann",
            )
            .unwrap();
        let (present, present_token) = source
            .issue_for_account(
                &bo_credential,
                WorldScopes::JOIN,
                CapabilityBounds::default(),
                "Bo spectator",
            )
            .unwrap();
        let (newcomer, new_token) = source
            .issue_for_account(
                &cy_credential,
                WorldScopes::JOIN,
                CapabilityBounds::default(),
                "Cy spectator",
            )
            .unwrap();
        let source_directory = source.directory().clone();
        let entries = vec![
            JournalEntry::Created {
                world_id: world_id.to_owned(),
                version: super::super::MAX_JOURNAL_VERSION,
            },
            source.issued_entry(owner.id).unwrap(),
            source.issued_entry(present.id).unwrap(),
            source.issued_entry(newcomer.id).unwrap(),
            JournalEntry::System {
                event: WorldEvent {
                    sequence: 0,
                    participant_id: 0,
                    kind: WorldEventKind::System {
                        event: serde_json::json!({
                            "cap": "players",
                            "event": "joined",
                            "participant": {"id": present.id, "name": "Bo spectator"}
                        })
                        .to_string(),
                    },
                },
            },
        ];
        let journal_bytes = journal(&entries);
        let subjects = BTreeSet::from([ann_account, bo_account, cy_account]);
        drop(source);
        let restored = restore_replica_journal(
            world_id,
            WorldLimits::default(),
            &journal_bytes,
            &source_directory,
            &subjects,
        )
        .unwrap();
        assert_eq!(restored.presence.get(&present.id), Some(&1));
        assert!(!restored.presence.contains_key(&newcomer.id));
        AdmissionFixture {
            restored,
            present_token,
            present_id: present.id,
            new_token,
            new_id: newcomer.id,
        }
    }

    fn writer_key() -> ed25519_dalek::SigningKey {
        ed25519_dalek::SigningKey::from_bytes(&[11_u8; 32])
    }

    fn gate_for(
        restored: &ReplicaRestore,
        world_id: &str,
        lease: Option<crate::world::SignedAdmissionLease>,
    ) -> crate::world::ReplicaAdmissionGate {
        crate::world::ReplicaAdmissionGate::new(
            lease,
            *writer_key().verifying_key().as_bytes(),
            world_id,
            restored.presence.keys().copied().collect(),
        )
    }

    // Oracle: policy B ruling (#806 comment 6634842315) — a replica may
    // admit new spectators during a writer outage only under a
    // writer-signed admission lease; existing verified sessions are
    // unaffected either way.
    #[tokio::test]
    async fn admission_gate_with_a_valid_lease_admits_the_new_spectator() {
        let world_id = "replica-admission-valid-test";
        let fixture = admission_fixture(world_id);
        let now = crate::world::unix_ms();
        let lease =
            crate::world::SignedAdmissionLease::issue(world_id, &writer_key(), now, 3_600_000)
                .unwrap();
        let gate = gate_for(&fixture.restored, world_id, Some(lease));
        let updates = Arc::new(AtomicUsize::new(0));
        let (replica, _cursor) =
            serve_replica_with_admission(fixture.restored, program(updates), Some(gate)).unwrap();
        assert_eq!(
            replica
                .participant_id(fixture.present_token.clone())
                .await
                .unwrap(),
            fixture.present_id
        );
        assert_eq!(
            replica
                .participant_id(fixture.new_token.clone())
                .await
                .unwrap(),
            fixture.new_id
        );
        assert!(replica.snapshot(fixture.new_token.clone()).await.is_ok());
        replica.shutdown().await.unwrap();
    }

    // Oracle: policy B ruling — when the lease expires, new admissions
    // stop until resync; the participant present at the cursor keeps
    // being served.
    #[tokio::test]
    async fn admission_gate_with_an_expired_lease_stops_new_spectators_only() {
        let world_id = "replica-admission-expired-test";
        let fixture = admission_fixture(world_id);
        let now = crate::world::unix_ms();
        let lease = crate::world::SignedAdmissionLease::issue(
            world_id,
            &writer_key(),
            now - 7_200_000,
            3_600_000,
        )
        .unwrap();
        let gate = gate_for(&fixture.restored, world_id, Some(lease));
        let updates = Arc::new(AtomicUsize::new(0));
        let (replica, _cursor) =
            serve_replica_with_admission(fixture.restored, program(updates), Some(gate)).unwrap();
        assert_eq!(
            replica
                .participant_id(fixture.present_token.clone())
                .await
                .unwrap(),
            fixture.present_id
        );
        assert!(
            replica
                .snapshot(fixture.present_token.clone())
                .await
                .is_ok()
        );
        let refused = replica.participant_id(fixture.new_token.clone()).await;
        assert!(
            refused.is_err(),
            "expired lease must refuse the new spectator"
        );
        assert!(
            format!("{:#}", refused.unwrap_err()).contains("replica admission refused"),
            "refusal names the admission gate"
        );
        assert!(replica.snapshot(fixture.new_token.clone()).await.is_err());
        assert!(
            replica
                .authorize(fixture.new_token.clone(), WorldScopes::JOIN)
                .await
                .is_err()
        );
        replica.shutdown().await.unwrap();
    }

    // Oracle: policy B ruling — no lease held means nothing admits a
    // new spectator while the writer is unreachable; existing
    // participants are still served.
    #[tokio::test]
    async fn admission_gate_without_a_lease_admits_no_new_spectators() {
        let world_id = "replica-admission-none-test";
        let fixture = admission_fixture(world_id);
        let gate = gate_for(&fixture.restored, world_id, None);
        let updates = Arc::new(AtomicUsize::new(0));
        let (replica, _cursor) =
            serve_replica_with_admission(fixture.restored, program(updates), Some(gate)).unwrap();
        assert!(
            replica
                .snapshot(fixture.present_token.clone())
                .await
                .is_ok()
        );
        assert!(
            replica
                .participant_id(fixture.new_token.clone())
                .await
                .is_err()
        );
        replica.shutdown().await.unwrap();
    }

    // Oracle: phase-4 posture — a replica served without a gate keeps
    // journal authorization as its only admission rule (the gate is
    // installed by the serving path, never implied).
    #[tokio::test]
    async fn ungated_replica_keeps_journal_only_admission() {
        let world_id = "replica-admission-ungated-test";
        let fixture = admission_fixture(world_id);
        let updates = Arc::new(AtomicUsize::new(0));
        let (replica, _cursor) = serve_replica(fixture.restored, program(updates)).unwrap();
        assert_eq!(
            replica
                .participant_id(fixture.new_token.clone())
                .await
                .unwrap(),
            fixture.new_id
        );
        replica.shutdown().await.unwrap();
    }

    #[test]
    fn verified_replica_journal_parser_refuses_partial_or_wrong_world_bytes() {
        let valid = journal(&[JournalEntry::Created {
            world_id: "replica-parser-test".to_owned(),
            version: super::super::JOURNAL_VERSION,
        }]);
        assert_eq!(
            parse_replica_journal(&valid, "replica-parser-test")
                .unwrap()
                .len(),
            1
        );
        assert!(parse_replica_journal(&valid[..valid.len() - 1], "replica-parser-test").is_err());
        assert!(parse_replica_journal(&valid, "another-world").is_err());
        assert!(parse_replica_journal(b"not json\n", "replica-parser-test").is_err());
    }

    #[test]
    fn serve_replica_refuses_a_checkpoint_until_its_snapshot_is_restored() {
        let world_id = "replica-checkpoint-test";
        let restored = WorldCore::restore_replica(
            world_id,
            WorldLimits::default(),
            [JournalEntry::Created {
                world_id: world_id.to_owned(),
                version: super::super::JOURNAL_VERSION,
            }],
        )
        .unwrap();
        let replica = ReplicaRestore {
            core: restored.core,
            program: Some(RestoredProgram {
                module_hash: "ab".repeat(32),
                seed: 1,
                snapshot: Some("checkpoint state".to_owned()),
                provenance: None,
            }),
            replay: Vec::new(),
            presence: restored.presence,
            cursor: ReplicaCursor {
                entries: 1,
                sequence: 0,
                header_version: super::super::JOURNAL_VERSION,
            },
        };
        let error = serve_replica(replica, Box::new(Counter { count: 0 })).unwrap_err();
        assert!(error.to_string().contains("checkpoint snapshot"));
    }

    #[test]
    fn serve_replica_refuses_an_unrestored_checkpoint_snapshot() {
        let world_id = "replica-checkpoint-test";
        let restored = WorldCore::restore_replica(
            world_id,
            WorldLimits::default(),
            [JournalEntry::Created {
                world_id: world_id.to_owned(),
                version: super::super::JOURNAL_VERSION,
            }],
        )
        .unwrap();
        let replica = ReplicaRestore {
            core: restored.core,
            program: Some(RestoredProgram {
                module_hash: "ab".repeat(32),
                seed: 1,
                snapshot: Some("checkpoint state".to_owned()),
                provenance: None,
            }),
            replay: Vec::new(),
            presence: restored.presence,
            cursor: ReplicaCursor {
                entries: 1,
                sequence: 0,
                header_version: super::super::JOURNAL_VERSION,
            },
        };
        let error = serve_replica(replica, Box::new(Counter { count: 0 })).unwrap_err();
        assert!(error.to_string().contains("checkpoint snapshot"));
    }

    /// Counts inputs; records are the count. Mirrors the writer/reader
    /// contract in `world::tests` so parity compares real program state.
    struct Counter {
        count: u64,
    }

    impl WorldProgram for Counter {
        fn update(&mut self, event: &WorldEvent) -> Result<()> {
            if let WorldEventKind::Input(_) = &event.kind {
                self.count += 1;
            }
            Ok(())
        }

        fn records(&mut self) -> Result<Option<String>> {
            Ok(Some(format!("{{\"count\":{}}}", self.count)))
        }
    }

    /// Drive a writer actor over a real [`FileJournal`](crate::world_store::FileJournal),
    /// then serve its exact bytes from a replica with the writer shut down:
    /// offline startup reaches the writer's sequence and `Records`.
    #[tokio::test]
    async fn replica_reaches_the_writer_sequence_and_records_offline() {
        use crate::world::WorldJournal;
        use crate::world_store::FileJournal;

        let world_id = "replica-offline-test";
        let dir = tempfile::TempDir::new().unwrap();
        let journal_path = dir.path().join("writer.jsonl");
        let mut journal = FileJournal::open(&journal_path, world_id).unwrap().0;
        let mut core = WorldCore::new(world_id, WorldLimits::default()).unwrap();
        let (ann, ann_token) = core
            .issue_capability("ann", WorldScopes::GUEST, CapabilityBounds::default())
            .unwrap();
        journal.append(&core.issued_entry(ann.id).unwrap()).unwrap();
        let writer = WorldHandle::spawn_durable(
            core,
            Box::new(Counter { count: 0 }),
            Some(Box::new(journal)),
        );
        writer
            .input(ann_token.clone(), b"a".to_vec())
            .await
            .unwrap();
        writer
            .input(ann_token.clone(), b"b".to_vec())
            .await
            .unwrap();
        let (writer_sequence, writer_records) = writer.records();
        assert_eq!(writer_sequence, 2);
        assert_eq!(writer_records["count"], 2);
        // The writer is gone from here on: shutdown drops the actor and the
        // test never touches the writer handle again.
        let journal_bytes = std::fs::read(&journal_path).unwrap();
        writer.shutdown().await.unwrap();

        let restored = restore_replica_journal(
            world_id,
            WorldLimits::default(),
            &journal_bytes,
            &crate::directory::Directory::new(),
            &BTreeSet::new(),
        )
        .unwrap();
        let (replica, cursor) = serve_replica(restored, Box::new(Counter { count: 0 })).unwrap();
        assert!(replica.is_read_only());
        assert_eq!(cursor.sequence, writer_sequence);
        // Six journal entries: the header, the issued capability, and
        // each input's append stamp ahead of its committed event
        // (#13938 item 1).
        assert_eq!(cursor.entries, 6);
        let (replica_sequence, replica_records) = replica.records();
        assert_eq!(replica_sequence, writer_sequence);
        assert_eq!(*replica_records, *writer_records);
        // The bearer token from the writer journal authorizes spectator
        // reads on the replica with no writer contact.
        let snapshot = replica.snapshot(ann_token.clone()).await.unwrap();
        assert_eq!(snapshot.current_sequence, writer_sequence);
        assert_eq!(snapshot.events.len(), 2);
        replica.shutdown().await.unwrap();
    }

    /// Oracle for the #20628 scope decision: a replica restored from a
    /// verified prefix of the writer journal stands exactly at that
    /// prefix — the cursor it advertises is the prefix's sequence, its
    /// records hold only the prefix's inputs, and it serves reads at
    /// that sequence while the writer's later inputs stay invisible.
    #[tokio::test]
    async fn replica_from_a_verified_prefix_stands_at_the_prefix_cursor() {
        use crate::world::WorldJournal;
        use crate::world_store::FileJournal;

        let world_id = "replica-prefix-test";
        let dir = tempfile::TempDir::new().unwrap();
        let journal_path = dir.path().join("writer.jsonl");
        let mut journal = FileJournal::open(&journal_path, world_id).unwrap().0;
        let mut core = WorldCore::new(world_id, WorldLimits::default()).unwrap();
        let (ann, ann_token) = core
            .issue_capability("ann", WorldScopes::GUEST, CapabilityBounds::default())
            .unwrap();
        journal.append(&core.issued_entry(ann.id).unwrap()).unwrap();
        let writer = WorldHandle::spawn_durable(
            core,
            Box::new(Counter { count: 0 }),
            Some(Box::new(journal)),
        );
        writer
            .input(ann_token.clone(), b"a".to_vec())
            .await
            .unwrap();
        writer
            .input(ann_token.clone(), b"b".to_vec())
            .await
            .unwrap();
        let (writer_sequence, _) = writer.records();
        assert_eq!(writer_sequence, 2);
        writer.shutdown().await.unwrap();

        let journal_bytes = std::fs::read(&journal_path).unwrap();
        // Six entries: the header, the issued capability, and each
        // input's append stamp ahead of its committed event (#13938
        // item 1). The verified prefix through the first input's event
        // is the first four lines.
        let prefix_len: usize = journal_bytes
            .split_inclusive(|byte| *byte == b'\n')
            .take(4)
            .map(|line| line.len())
            .sum();
        let restored = restore_replica_journal(
            world_id,
            WorldLimits::default(),
            &journal_bytes[..prefix_len],
            &crate::directory::Directory::new(),
            &BTreeSet::new(),
        )
        .unwrap();
        let (replica, cursor) = serve_replica(restored, Box::new(Counter { count: 0 })).unwrap();
        assert!(replica.is_read_only());
        assert_eq!(cursor.entries, 4);
        assert_eq!(cursor.sequence, 1);
        let (replica_sequence, replica_records) = replica.records();
        assert_eq!(replica_sequence, 1);
        assert_eq!(replica_records["count"], 1);
        let snapshot = replica.snapshot(ann_token.clone()).await.unwrap();
        assert_eq!(snapshot.current_sequence, 1);
        assert_eq!(snapshot.events.len(), 1);
        replica.shutdown().await.unwrap();
    }

    /// Every mutating handle path refuses on a replica; every read path
    /// serves. The journal bytes are unchanged by serving.
    #[tokio::test]
    async fn replica_refuses_every_mutation_and_serves_every_read() {
        use crate::world::{Authority, FileScope, Isolation};

        let world_id = "replica-read-only-test";
        let mut core = WorldCore::new(world_id, WorldLimits::default()).unwrap();
        let (ann, ann_token) = core
            .issue_capability("ann", WorldScopes::GUEST, CapabilityBounds::default())
            .unwrap();
        let entries = vec![
            JournalEntry::Created {
                world_id: world_id.to_owned(),
                version: super::super::MAX_JOURNAL_VERSION,
            },
            core.issued_entry(ann.id).unwrap(),
        ];
        let journal_bytes = journal(&entries);
        let restored = restore_replica_journal(
            world_id,
            WorldLimits::default(),
            &journal_bytes,
            &crate::directory::Directory::new(),
            &BTreeSet::new(),
        )
        .unwrap();
        let (replica, _) = serve_replica(restored, Box::new(Counter { count: 0 })).unwrap();

        // Reads serve.
        replica.snapshot(ann_token.clone()).await.unwrap();
        replica.events_after(ann_token.clone(), 0).await.unwrap();
        replica.view(ann_token.clone()).await.unwrap();
        replica.metrics().await.unwrap();
        replica.policy().await.unwrap();
        replica
            .directory(
                crate::directory_auth::Caller::default(),
                crate::directory_view::DirectoryAction::View,
                false,
            )
            .await
            .unwrap();
        let artifact_read = replica
            .directory(
                crate::directory_auth::Caller::default(),
                crate::directory_view::DirectoryAction::ReadArtifacts {
                    account: "01".repeat(32),
                    after: 0,
                },
                false,
            )
            .await;
        if let Err(error) = artifact_read {
            assert!(!format!("{error:#}").contains("read-only"));
        }

        // Mutations refuse with the replica error.
        let err = |result: Result<()>| format!("{result:?}");
        assert!(err(replica.chat(ann_token.clone(), "no").await.map(|_| ())).contains("read-only"));
        assert!(
            err(replica
                .input(ann_token.clone(), b"no".to_vec())
                .await
                .map(|_| ()))
            .contains("read-only")
        );
        assert!(
            err(replica.issue("bo", WorldScopes::GUEST).await.map(|_| ())).contains("read-only")
        );
        assert!(
            err(replica
                .attenuate(
                    ann_token.clone(),
                    WorldScopes::JOIN,
                    CapabilityBounds::default(),
                    "bo"
                )
                .await
                .map(|_| ()))
            .contains("read-only")
        );
        assert!(
            err(replica
                .delegate_to_friend(
                    ann_token.clone(),
                    "friend",
                    WorldScopes::JOIN,
                    CapabilityBounds::default(),
                    "friend",
                )
                .await
                .map(|_| ()))
            .contains("read-only")
        );
        assert!(
            !replica.revoke(ann.id).await.unwrap(),
            "replica revokes nothing"
        );
        assert!(
            err(replica
                .bind_author_key(ann_token.clone(), [9; 32])
                .await
                .map(|_| ()))
            .contains("read-only")
        );
        assert!(
            err(replica
                .install_program("ab".repeat(32), 1, Box::new(Counter { count: 0 }))
                .await
                .map(|_| ()))
            .contains("read-only")
        );
        assert!(
            err(replica
                .update_caps(vec!["chat.say".to_owned()], vec![])
                .await
                .map(|_| ()))
            .contains("read-only")
        );
        assert!(err(replica.set_caps_ceiling(vec![]).await.map(|_| ())).contains("read-only"));
        assert!(
            err(replica
                .set_execution_profile(crate::world_limits::WorldExecutionProfile::default())
                .await
                .map(|_| ()))
            .contains("read-only")
        );
        assert!(
            err(replica
                .set_isolation(Authority::Admin, Isolation::Unisolated)
                .await
                .map(|_| ()))
            .contains("read-only")
        );
        assert!(
            err(replica
                .set_cross_world_write(Authority::Admin, true)
                .await
                .map(|_| ()))
            .contains("read-only")
        );
        assert!(
            err(replica
                .force_cross_world_write(Authority::Admin)
                .await
                .map(|_| ()))
            .contains("read-only")
        );
        assert!(
            err(replica
                .set_file_scope(Authority::Admin, FileScope::Unrestricted, Some(true))
                .await
                .map(|_| ()))
            .contains("read-only")
        );
        assert!(
            err(replica
                .admin_schedule_at("s".to_owned(), 1_700_000_000_000)
                .await
                .map(|_| ()))
            .contains("read-only")
        );
        assert!(
            err(replica
                .admin_cancel_schedule("s".to_owned())
                .await
                .map(|_| ()))
            .contains("read-only")
        );
        assert!(
            replica
                .apply_directory_entry(crate::directory::DirectoryEntry::AccountKeyed {
                    id: "01".repeat(32),
                    name: "local write".to_owned(),
                })
                .await
                .is_err()
        );
        assert!(
            replica
                .directory(
                    crate::directory_auth::Caller::default(),
                    crate::directory_view::DirectoryAction::SignUp {
                        name: "local write".to_owned(),
                    },
                    false,
                )
                .await
                .is_err()
        );
        assert!(
            replica
                .directory(
                    crate::directory_auth::Caller::default(),
                    crate::directory_view::DirectoryAction::SignUp {
                        name: "local write".to_owned(),
                    },
                    false,
                )
                .await
                .is_err()
        );
        assert!(
            replica.replication_feed().await.is_err(),
            "a replica is never a replication source"
        );
        // Nothing was emitted or persisted anywhere.
        assert!(replica.subscribe().try_recv().is_err());
        assert_eq!(journal(&entries), journal_bytes);
        replica.shutdown().await.unwrap();
    }

    /// Oracle for the #20628 promotion posture: a serving replica never
    /// becomes the writer. It refuses input while serving; recovery after
    /// the writer is gone is a NEW writer incarnation — the operator
    /// stops the replica, restores the same verified journal bytes
    /// through the writer restore path (no replica mode), and spawns a
    /// fresh writer, which then commits past the replica's cursor.
    #[tokio::test]
    async fn replica_is_never_promoted_recovery_is_a_new_writer_restore() {
        use crate::world::WorldJournal;
        use crate::world_store::FileJournal;

        let world_id = "replica-promotion-test";
        let dir = tempfile::TempDir::new().unwrap();
        let journal_path = dir.path().join("writer.jsonl");
        let mut journal = FileJournal::open(&journal_path, world_id).unwrap().0;
        let mut core = WorldCore::new(world_id, WorldLimits::default()).unwrap();
        let (ann, ann_token) = core
            .issue_capability("ann", WorldScopes::GUEST, CapabilityBounds::default())
            .unwrap();
        journal.append(&core.issued_entry(ann.id).unwrap()).unwrap();
        let writer = WorldHandle::spawn_durable(
            core,
            Box::new(Counter { count: 0 }),
            Some(Box::new(journal)),
        );
        writer
            .input(ann_token.clone(), b"a".to_vec())
            .await
            .unwrap();
        writer
            .input(ann_token.clone(), b"b".to_vec())
            .await
            .unwrap();
        let (writer_sequence, _) = writer.records();
        assert_eq!(writer_sequence, 2);
        let journal_bytes = std::fs::read(&journal_path).unwrap();
        writer.shutdown().await.unwrap();

        // The replica serves the verified journal read-only and refuses
        // the input a promotion would have to accept.
        let restored = restore_replica_journal(
            world_id,
            WorldLimits::default(),
            &journal_bytes,
            &crate::directory::Directory::new(),
            &BTreeSet::new(),
        )
        .unwrap();
        assert!(restored.core.replica_mode);
        let (replica, cursor) = serve_replica(restored, Box::new(Counter { count: 0 })).unwrap();
        assert!(replica.is_read_only());
        assert_eq!(cursor.sequence, writer_sequence);
        assert!(
            replica
                .input(ann_token.clone(), b"promote me".to_vec())
                .await
                .is_err(),
            "a serving replica refuses input: it cannot be promoted in place"
        );
        let (replica_sequence, replica_records) = replica.records();
        assert_eq!(replica_sequence, writer_sequence);
        assert_eq!(replica_records["count"], 2);
        // The operator action that fences the single-writer invariant:
        // the replica stops serving BEFORE any new writer exists.
        replica.shutdown().await.unwrap();

        // Recovery is a fresh restore through the writer path from the
        // same verified bytes — a new incarnation, not a promotion.
        let entries = parse_replica_journal(&journal_bytes, world_id).unwrap();
        let restored_writer =
            WorldCore::restore(world_id, WorldLimits::default(), entries).unwrap();
        assert!(
            !restored_writer.core.replica_mode,
            "the writer restore path restores without replica mode"
        );
        let mut program = Counter { count: 0 };
        for event in &restored_writer.replay {
            program.update(event).unwrap();
        }
        let recovered =
            WorldHandle::spawn_restored(restored_writer.core, Box::new(program), None, None);
        assert!(!recovered.is_read_only());
        recovered
            .input(ann_token.clone(), b"c".to_vec())
            .await
            .unwrap();
        let (recovered_sequence, recovered_records) = recovered.records();
        assert_eq!(recovered_sequence, writer_sequence + 1);
        assert_eq!(recovered_records["count"], 3);
        recovered.shutdown().await.unwrap();
    }

    /// Without the directory facts, the friend-delegated spectator stops at
    /// authorization: the dependency phase 4 carries is load-bearing.
    #[tokio::test]
    async fn replica_without_directory_facts_rejects_the_delegated_spectator() {
        let world_id = "replica-facts-test";
        let mut source = WorldCore::new(world_id, WorldLimits::default()).unwrap();
        let (ann_credential, _) = source.directory_mut().sign_up("Ann").unwrap();
        let ann = source.directory().account_for(&ann_credential).unwrap();
        let (bo_credential, _) = source.directory_mut().sign_up("Bo").unwrap();
        let bo = source.directory().account_for(&bo_credential).unwrap();
        source
            .directory_mut()
            .verify_account(Actor::Server, &ann)
            .unwrap();
        source
            .directory_mut()
            .request_friend(&ann_credential, &bo, world_id, 1)
            .unwrap();
        source
            .directory_mut()
            .accept_friend(&bo_credential, &ann, world_id, 2)
            .unwrap();
        let (_, owner_token) = source
            .issue_for_account(
                &ann_credential,
                WorldScopes::ALL,
                CapabilityBounds::default(),
                "Ann",
            )
            .unwrap();
        let (spectator, spectator_token) = source
            .delegate_to_friend(
                &owner_token,
                &bo,
                WorldScopes::JOIN,
                CapabilityBounds::default(),
                "Bo",
            )
            .unwrap();
        let entries = vec![
            JournalEntry::Created {
                world_id: world_id.to_owned(),
                version: super::super::MAX_JOURNAL_VERSION,
            },
            source.issued_entry(1).unwrap(),
            source.issued_entry(spectator.id).unwrap(),
        ];
        let journal_bytes = journal(&entries);
        let subjects = BTreeSet::from([ann, bo]);
        drop(source);

        let restored = restore_replica_journal(
            world_id,
            WorldLimits::default(),
            &journal_bytes,
            &crate::directory::Directory::new(),
            &subjects,
        )
        .unwrap();
        let (replica, _) = serve_replica(restored, Box::new(Counter { count: 0 })).unwrap();
        assert!(
            replica.snapshot(spectator_token).await.is_err(),
            "an empty directory must not authorize the friend delegation"
        );
        replica.shutdown().await.unwrap();
    }

    /// The existing world session protocol serves spectators from a replica
    /// and refuses its writes, with no session-layer changes.
    #[tokio::test]
    async fn replica_serves_spectator_sessions_over_the_existing_protocol() {
        use crate::world_hub::WorldHub;
        use crate::world_session::{
            Inbound, SessionConfig, SessionIo, WorldService, run_session_with,
        };
        use tokio::sync::mpsc;

        struct ChannelIo {
            inbound: mpsc::Receiver<Inbound>,
            outbound: mpsc::Sender<String>,
        }

        impl SessionIo for ChannelIo {
            async fn recv(&mut self) -> Inbound {
                self.inbound.recv().await.unwrap_or(Inbound::Closed)
            }

            async fn send(&mut self, frame: String) -> bool {
                self.outbound.send(frame).await.is_ok()
            }
        }

        let world_id = "replica-session-test";
        let mut core = WorldCore::new(world_id, WorldLimits::default()).unwrap();
        let (_, token) = core
            .issue_capability("spectator", WorldScopes::JOIN, CapabilityBounds::default())
            .unwrap();
        let entries = vec![
            JournalEntry::Created {
                world_id: world_id.to_owned(),
                version: super::super::MAX_JOURNAL_VERSION,
            },
            core.issued_entry(1).unwrap(),
        ];
        let journal_bytes = journal(&entries);
        drop(core);
        let restored = restore_replica_journal(
            world_id,
            WorldLimits::default(),
            &journal_bytes,
            &crate::directory::Directory::new(),
            &BTreeSet::new(),
        )
        .unwrap();
        let (replica, _) = serve_replica(restored, Box::new(Counter { count: 0 })).unwrap();
        let initial_sequence = replica
            .snapshot(token.clone())
            .await
            .unwrap()
            .current_sequence;
        let hub = WorldHub::single(WorldService::new(replica.clone(), None));
        let (to_server, inbound) = mpsc::channel(16);
        let (outbound, mut from_server) = mpsc::channel(64);
        tokio::spawn(async move {
            let mut io = ChannelIo { inbound, outbound };
            run_session_with(&hub, &mut io, SessionConfig::default()).await;
        });

        async fn drain(from_server: &mut mpsc::Receiver<String>) -> Vec<serde_json::Value> {
            let mut frames = Vec::new();
            while let Ok(Some(text)) =
                tokio::time::timeout(std::time::Duration::from_millis(300), from_server.recv())
                    .await
            {
                frames.push(serde_json::from_str(&text).unwrap());
            }
            frames
        }

        let cap = token.expose().to_owned();
        to_server
            .send(Inbound::Text(
                serde_json::json!({"type": "join", "capability": cap, "after": null}).to_string(),
            ))
            .await
            .unwrap();
        let frames = drain(&mut from_server).await;
        assert!(
            frames.iter().any(|frame| frame["type"] == "snapshot"),
            "spectator joins: {frames:?}"
        );

        to_server
            .send(Inbound::Text(
                serde_json::json!({"type": "chat", "text": "hi"}).to_string(),
            ))
            .await
            .unwrap();
        let frames = drain(&mut from_server).await;
        // Oracle: replica scopes project to JOIN, so the session's CHAT
        // preflight refuses before dispatch. The actor remains read-only too.
        assert!(
            frames
                .iter()
                .any(|frame| frame["type"] == "error" && frame["message"] == "join denied"),
            "spectator chat refuses: {frames:?}"
        );
        assert!(!frames.iter().any(|frame| frame["type"] == "event"));
        let error = replica
            .chat(token.clone(), "hi".to_owned())
            .await
            .unwrap_err();
        assert!(error.to_string().contains("read-only"), "{error:#}");
        assert_eq!(
            replica
                .snapshot(token.clone())
                .await
                .unwrap()
                .current_sequence,
            initial_sequence
        );

        to_server
            .send(Inbound::Text(serde_json::json!({"type": "records", "capability": cap, "prefix": null, "after": null}).to_string()))
            .await
            .unwrap();
        let frames = drain(&mut from_server).await;
        assert!(
            frames.iter().any(|frame| frame["type"] == "records"),
            "spectator reads records: {frames:?}"
        );
        drop(to_server);
    }

    #[tokio::test]
    async fn staleness_contract_and_world_handle_accessors() {
        let world_id = "staleness-unit-world";
        let mut core = WorldCore::new(world_id, WorldLimits::default()).unwrap();
        let (_, token) = core
            .issue_capability("spec", WorldScopes::JOIN, CapabilityBounds::default())
            .unwrap();
        let entries = vec![
            JournalEntry::Created {
                world_id: world_id.to_owned(),
                version: MAX_JOURNAL_VERSION,
            },
            core.issued_entry(1).unwrap(),
        ];
        let journal_bytes = journal(&entries);

        let inspected = inspect_replica_cursor(world_id, &journal_bytes).unwrap();
        assert_eq!(
            inspected,
            ReplicaCursor {
                entries: 2,
                sequence: 0,
                header_version: MAX_JOURNAL_VERSION,
            }
        );

        // Writer handle exposes None for all replica accessors and structurally
        // refuses attaching replica status.
        let writer = WorldHandle::spawn(core);
        assert!(!writer.is_read_only());
        assert_eq!(writer.replica_cursor(), None);
        assert_eq!(writer.replica_status(), None);
        assert_eq!(
            writer.replica_staleness_against(WriterHead::new(2, Some(0))),
            None
        );
        let attach_err = writer
            .clone()
            .with_replica_status(ReplicaStatus::new(world_id, inspected))
            .unwrap_err();
        assert!(
            format!("{attach_err:#}").contains("read-only"),
            "expected read-only refusal on writable handle, got: {attach_err:#}"
        );
        let _ = writer.shutdown().await;

        let restored = restore_replica_journal(
            world_id,
            WorldLimits::default(),
            &journal_bytes,
            &crate::directory::Directory::new(),
            &BTreeSet::new(),
        )
        .unwrap();
        let digest = crate::world_export::journal_digest_bytes(&journal_bytes);
        let source_hex = "ab".repeat(32);
        let status = ReplicaStatus::new(world_id, inspected)
            .with_source_key_hex(&source_hex)
            .with_verified_at_unix_secs(1_700_000_001)
            .with_journal_digest(&digest);
        let (replica, cursor) = serve_replica_with_status(
            restored,
            Box::new(Counter { count: 0 }),
            None,
            status.clone(),
        )
        .unwrap();
        assert_eq!(cursor, inspected);
        assert!(replica.is_read_only());
        assert_eq!(replica.replica_cursor(), Some(inspected));
        assert_eq!(replica.replica_status(), Some(&status));

        let json = serde_json::to_value(replica.replica_status().unwrap()).unwrap();
        assert_eq!(json["world_id"], world_id);
        assert_eq!(json["entries"], 2);
        assert_eq!(json["sequence"], 0);
        assert_eq!(json["is_replica"], true);
        assert_eq!(json["promotion_policy"], "never_promote");
        assert_eq!(json["source_key_hex"], source_hex);

        // Caught up with matching digest.
        let caught_up = replica
            .replica_staleness_against(
                WriterHead::from_cursor(inspected).with_journal_digest(&digest),
            )
            .unwrap();
        assert_eq!(
            caught_up.lag.as_ref().unwrap().state,
            ReplicaLagState::CaughtUp
        );
        assert_eq!(caught_up.lag.as_ref().unwrap().lag_entries, 0);
        assert_eq!(caught_up.lag.as_ref().unwrap().behind_sequence, Some(0));

        // Behind writer head.
        let behind = replica
            .replica_staleness_against(WriterHead::new(5, Some(2)))
            .unwrap();
        assert_eq!(behind.lag.as_ref().unwrap().state, ReplicaLagState::Behind);
        assert_eq!(behind.lag.as_ref().unwrap().lag_entries, 3);
        assert_eq!(behind.lag.as_ref().unwrap().behind_sequence, Some(2));

        // Ahead of empty writer head (zero underflow).
        let ahead = replica
            .replica_staleness_against(WriterHead::new(0, Some(0)))
            .unwrap();
        assert_eq!(
            ahead.lag.as_ref().unwrap().state,
            ReplicaLagState::AheadOrDiverged
        );
        assert_eq!(ahead.lag.as_ref().unwrap().lag_entries, 0);
        assert_eq!(ahead.lag.as_ref().unwrap().ahead_entries, 2);

        // Digest mismatch at equal cursor.
        let diverged = replica
            .replica_staleness_against(
                WriterHead::from_cursor(inspected).with_journal_digest("cd".repeat(32)),
            )
            .unwrap();
        assert_eq!(
            diverged.lag.as_ref().unwrap().state,
            ReplicaLagState::AheadOrDiverged
        );

        // Sequence divergence at equal entries.
        let seq_div = replica
            .replica_staleness_against(WriterHead::new(2, Some(1)))
            .unwrap();
        assert_eq!(
            seq_div.lag.as_ref().unwrap().state,
            ReplicaLagState::SequenceDiverged
        );

        // PromotionPolicy fails closed on non-never_promote strings.
        for bad in [r#""allow""#, r#""promote""#, r#""manual""#, r#""""#] {
            assert!(serde_json::from_str::<PromotionPolicy>(bad).is_err());
        }

        // Validation refuses is_replica == false and bad hex keys/digests.
        let mut bad_status = status.clone();
        bad_status.is_replica = false;
        assert!(bad_status.validate().is_err());
        let mut bad_key = status.clone();
        bad_key.source_key_hex = Some("not-hex".to_owned());
        assert!(bad_key.validate().is_err());

        // Spectator read works; chat refuses.
        assert_eq!(
            replica
                .snapshot(token.clone())
                .await
                .unwrap()
                .current_sequence,
            0
        );
        assert!(replica.chat(token, "blocked".to_owned()).await.is_err());
        let _ = replica.shutdown().await;
    }

    /// Oracle: a hosted member join must come from the configured replica's
    /// verified cursor, while the writer's newer input remains unseen and
    /// the replica refuses writes.
    #[tokio::test]
    async fn hosted_join_uses_configured_read_replica() {
        use crate::world::WorldJournal;
        use crate::world_hub::WorldHub;
        use crate::world_session::{
            Inbound, SessionConfig, SessionIo, WorldService, run_session_with,
        };
        use crate::world_store::FileJournal;
        use tokio::sync::mpsc;

        struct ChannelIo {
            inbound: mpsc::Receiver<Inbound>,
            outbound: mpsc::Sender<String>,
        }

        impl SessionIo for ChannelIo {
            async fn recv(&mut self) -> Inbound {
                self.inbound.recv().await.unwrap_or(Inbound::Closed)
            }

            async fn send(&mut self, frame: String) -> bool {
                self.outbound.send(frame).await.is_ok()
            }
        }

        let world_id = "hosted-read-replica-join";
        let dir = tempfile::TempDir::new().unwrap();
        let journal_path = dir.path().join("writer.jsonl");
        let mut journal = FileJournal::open(&journal_path, world_id).unwrap().0;
        let mut core = WorldCore::new(world_id, WorldLimits::default()).unwrap();
        let (ann, token) = core
            .issue_capability("ann", WorldScopes::GUEST, CapabilityBounds::default())
            .unwrap();
        journal.append(&core.issued_entry(ann.id).unwrap()).unwrap();
        let writer = WorldHandle::spawn_durable(
            core,
            Box::new(Counter { count: 0 }),
            Some(Box::new(journal)),
        );

        writer
            .input(token.clone(), b"replica prefix".to_vec())
            .await
            .unwrap();
        let verified_prefix = std::fs::read(&journal_path).unwrap();
        let restored = restore_replica_journal(
            world_id,
            WorldLimits::default(),
            &verified_prefix,
            &crate::directory::Directory::new(),
            &BTreeSet::new(),
        )
        .unwrap();
        let (replica, cursor) = serve_replica(restored, Box::new(Counter { count: 0 })).unwrap();
        assert!(replica.is_read_only());
        assert_eq!(cursor.sequence, 1);

        writer
            .input(token.clone(), b"writer is newer".to_vec())
            .await
            .unwrap();
        let writer_sequence = writer.records().0;
        assert_eq!(writer_sequence, 2);

        let replica_service = WorldService::new(replica.clone(), None);
        let writer_service = WorldService::new(writer.clone(), Some("admin".to_owned()))
            .with_member_read_replica(replica_service)
            .unwrap();
        let hub = WorldHub::single(writer_service);
        let (to_server, inbound) = mpsc::channel(16);
        let (outbound, mut from_server) = mpsc::channel(64);
        let server = tokio::spawn(async move {
            let mut io = ChannelIo { inbound, outbound };
            run_session_with(&hub, &mut io, SessionConfig::default()).await;
        });

        to_server
            .send(Inbound::Text(
                serde_json::json!({
                    "type": "join",
                    "capability": token.expose(),
                    "after": null
                })
                .to_string(),
            ))
            .await
            .unwrap();
        let mut frames = Vec::new();
        while let Ok(Some(text)) =
            tokio::time::timeout(std::time::Duration::from_millis(300), from_server.recv()).await
        {
            frames.push(serde_json::from_str::<serde_json::Value>(&text).unwrap());
        }
        let snapshot = frames
            .iter()
            .find(|frame| frame["type"] == "snapshot")
            .unwrap_or_else(|| panic!("hosted join did not return a snapshot: {frames:?}"));
        assert_eq!(snapshot["snapshot"]["current_sequence"], cursor.sequence);
        assert_eq!(
            snapshot["snapshot"]["replica"]["verified_through_sequence"],
            cursor.sequence
        );
        assert_ne!(
            snapshot["snapshot"]["current_sequence"], writer_sequence,
            "the join must use the configured replica, not the newer writer"
        );

        let before = replica.records().0;
        let error = replica
            .input(token, b"replica must not commit".to_vec())
            .await
            .unwrap_err();
        assert!(error.to_string().contains("read-only"), "{error:#}");
        assert_eq!(replica.records().0, before);
        assert_eq!(writer.records().0, writer_sequence);

        drop(to_server);
        server.await.unwrap();
        replica.shutdown().await.unwrap();
        writer.shutdown().await.unwrap();
    }

    mod property_tests {
        use super::*;
        use proptest::prelude::*;

        proptest! {
            #[test]
            fn parse_replica_journal_round_trips_valid_streams(
                world_id in "[a-z][a-z0-9-]{0,20}",
                version in 1u32..=MAX_JOURNAL_VERSION,
                caps in proptest::collection::vec("[a-z._]{1,16}", 0..=8),
            ) {
                let mut entries = vec![JournalEntry::Created {
                    world_id: world_id.clone(),
                    version,
                }];
                for cap in &caps {
                    entries.push(JournalEntry::CapsGranted {
                        granted: vec![cap.clone()],
                    });
                }
                let bytes: Vec<u8> = entries.iter().flat_map(journal_entry_line).collect();
                let parsed = parse_replica_journal(&bytes, &world_id).unwrap();
                prop_assert_eq!(parsed.len(), entries.len());
            }

            #[test]
            fn parse_replica_journal_rejects_wrong_world_bad_version_and_second_header(
                world_id in "[a-z][a-z0-9-]{0,16}",
                other_suffix in "[a-z0-9]{1,8}",
                version in 1u32..=MAX_JOURNAL_VERSION,
            ) {
                let header = journal_entry_line(&JournalEntry::Created {
                    world_id: world_id.clone(),
                    version,
                });
                let wrong_world = format!("{world_id}-{other_suffix}");
                prop_assert!(parse_replica_journal(&header, &wrong_world).is_err());
                prop_assert!(parse_replica_journal(&header[..header.len() - 1], &world_id).is_err());

                let mut doubled = header.clone();
                doubled.extend_from_slice(&header);
                prop_assert!(parse_replica_journal(&doubled, &world_id).is_err());

                let zero_ver = journal_entry_line(&JournalEntry::Created {
                    world_id: world_id.clone(),
                    version: 0,
                });
                prop_assert!(parse_replica_journal(&zero_ver, &world_id).is_err());

                let high_ver = journal_entry_line(&JournalEntry::Created {
                    world_id: world_id.clone(),
                    version: MAX_JOURNAL_VERSION.saturating_add(1),
                });
                prop_assert!(parse_replica_journal(&high_ver, &world_id).is_err());
            }

            #[test]
            fn parse_replica_journal_rejects_duplicate_json_keys(
                world_id in "[a-z][a-z0-9-]{0,16}",
                version in 1u32..=MAX_JOURNAL_VERSION,
            ) {
                let header = journal_entry_line(&JournalEntry::Created {
                    world_id: world_id.clone(),
                    version,
                });
                let cap_line = journal_entry_line(&JournalEntry::CapsGranted {
                    granted: vec!["chat".to_string()],
                });
                let mut dup_line = br#"{"x":1,"x":2,"#.to_vec();
                dup_line.extend_from_slice(&cap_line[1..]);
                let mut combined = header;
                combined.extend_from_slice(&dup_line);
                prop_assert!(parse_replica_journal(&combined, &world_id).is_err());
            }

            #[test]
            fn replica_freshness_serializes_exact_sequence(seq in any::<u64>()) {
                let val = serde_json::to_value(ReplicaFreshness {
                    verified_through_sequence: seq,
                })
                .unwrap();
                prop_assert_eq!(val["verified_through_sequence"].as_u64(), Some(seq));
            }
        }
    }
}

//! The VFS reconciler: the projector's measuring stick, run per
//! scope on a timer and after any rejected record (#18489, §4
//! slice).
//!
//! Design of record: `doc/2026-11-25T01-18-12Z_design_atlas_vfs_h3_harvester_seam_14179/note.md`
//! (H3, #14179), §4. Slices 1–2 landed the projector core
//! ([`crate::vfs_projector`]) and the serving-database store
//! ([`crate::vfs_turso_store`]); this module is the remaining §4
//! step function. A timer (default every
//! [`RECONCILE_INTERVAL_SECS`] seconds) or a caller that just saw a
//! rejection calls [`reconcile`], which performs, in order:
//!
//! 1. **Missed snapshots.** When the scope's #9114 sidecar head
//!    (supplied by the caller, who owns the head's storage) is above
//!    the folded `head_generation`, walk `parent_snapshot_id` back
//!    from the head snapshot — fetched from the bucket at its
//!    layout key — to the folded head, then fold the missing
//!    snapshots in generation order through the projector's own
//!    [`run`](crate::vfs_projector::run), so a healed record goes
//!    through exactly the fold path a notification would have used.
//! 2. **Missed tombstones.** List the scope's `tombstones/` prefix,
//!    decode what is there, and fold any record not yet folded whose
//!    order follows the cursor. An unfolded tombstone whose order is
//!    at or before the cursor can no longer fold: it is reported in
//!    [`ReconcileOutcome::behind_cursor`] for its producer to
//!    re-issue against the current head (H3 §2). Objects under the
//!    prefix that do not decode are skipped — they cannot fold, and
//!    the producer republishes (§6).
//! 3. **Seal.** When `vfs_unsealed` reaches the H2 §4.4 record
//!    threshold ([`ReconcileConfig::seal_threshold_records`],
//!    default 1,000), seal a generation through
//!    [`seal_scope`](crate::vfs_projector::seal_scope). Different
//!    bytes already at the manifest's key are a divergence (§4.1),
//!    reported, not overwritten.
//! 4. **Audit.** Rebuild the scope from the bucket at the latest
//!    sealed manifest (H2 §5 steps 1–6, without the swap, via
//!    [`crate::vfs_rebuild::rebuild`]); the rebuild itself checks
//!    the projection digest against that manifest. A failed rebuild
//!    or a §5.2 traceability finding over the rebuilt rows is a
//!    divergence (§6): reported in
//!    [`ReconcileOutcome::divergence`], never repaired by editing
//!    rows — the bucket is the authority and a rebuild-and-swap is
//!    the caller's recovery.
//!
//! Nothing here writes rows except through the projector's
//! cursor-CAS transactions, so the single-writer invariant (§1)
//! holds for the reconciler exactly as for the notification paths.

use std::fmt;
use std::time::Duration;

use ed25519_dalek::SigningKey;
use id_core::hash_profile::ProfileDispatch;

use crate::sidecar_snapshot::SidecarHeadV1;
use crate::vfs_manifest::{EpochKey, Layout};
use crate::vfs_projector::{
    BucketPut, FoldRecord, MAX_CHUNK, Rejection, RunError, ScopeState, ScopeStore, SealError,
    Sealed, audit, folded_records, run, seal_scope,
};
use crate::vfs_rebuild::{RebuildError, rebuild};

/// The reconciler's default timer cadence (H3 §4): five minutes.
pub const RECONCILE_INTERVAL_SECS: u64 = 300;

/// The reconciler's default timer cadence, as a [`Duration`].
pub const RECONCILE_INTERVAL: Duration = Duration::from_secs(RECONCILE_INTERVAL_SECS);

/// The H2 §4.4 default seal threshold: a generation seals once this
/// many records sit unsealed.
pub const DEFAULT_SEAL_THRESHOLD_RECORDS: usize = 1_000;

/// Reconciler settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReconcileConfig {
    /// Seal once at least this many records are unsealed (H2 §4.4's
    /// N; at least 1 — an empty generation never seals).
    pub seal_threshold_records: usize,
}

impl Default for ReconcileConfig {
    fn default() -> Self {
        Self {
            seal_threshold_records: DEFAULT_SEAL_THRESHOLD_RECORDS,
        }
    }
}

/// An unfolded record whose order is at or before the cursor: it can
/// no longer fold, so its producer must re-issue it (H3 §4 step 2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BehindCursor {
    /// The record's fold position.
    pub order: EpochKey,
    /// The record's id, in its text form.
    pub id: String,
}

/// How the §4 step-4 audit came out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditOutcome {
    /// The sealed epoch the audit rebuilt at.
    pub epoch: EpochKey,
    /// §5.2 traceability problems over the rebuilt rows; empty is
    /// clean.
    pub findings: usize,
}

/// A divergence between the serving tables and the bucket (H3 §6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Divergence {
    /// The rebuild at the latest sealed manifest failed — including
    /// a projection digest that differs from the manifest's.
    Rebuild(RebuildError),
    /// The §5.2 audit flagged rows of the rebuilt scope.
    Traceability {
        /// How many rows were flagged.
        findings: usize,
    },
    /// Different manifest bytes already sit at the seal's key
    /// (§4.1).
    SealManifest {
        /// The manifest key.
        key: String,
    },
}

impl fmt::Display for Divergence {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Rebuild(error) => write!(f, "audit rebuild: {error}"),
            Self::Traceability { findings } => {
                write!(f, "traceability audit flagged {findings} row(s)")
            }
            Self::SealManifest { key } => {
                write!(f, "different manifest already at {key}")
            }
        }
    }
}

/// What one [`reconcile`] pass did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReconcileOutcome {
    /// Missed snapshots folded in step 1.
    pub snapshots_folded: usize,
    /// Missed tombstones folded in step 2.
    pub tombstones_folded: usize,
    /// Listed tombstones skipped as already folded.
    pub skipped: usize,
    /// Signals queued by both fold steps.
    pub signals: usize,
    /// Unfolded records at or before the cursor, for their
    /// producers to re-issue.
    pub behind_cursor: Vec<BehindCursor>,
    /// The record a fold step stopped at, if any.
    pub rejected: Option<Rejection>,
    /// The generation sealed in step 3, if one sealed.
    pub sealed: Option<Sealed>,
    /// The step-4 audit, when a sealed manifest exists to audit at.
    pub audit: Option<AuditOutcome>,
    /// A divergence found by step 3 or step 4, if any.
    pub divergence: Option<Divergence>,
}

/// Why a reconcile pass stopped early. Folds committed before the
/// failure stand; a later pass resumes from the cursor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReconcileError {
    /// A fold step's projector run failed.
    Run(RunError),
    /// A seal transaction failed (a manifest-bytes divergence is
    /// reported in the outcome instead).
    Seal(SealError),
    /// The head snapshot object is not in the bucket.
    MissingSnapshot {
        /// The key it should sit at.
        key: String,
    },
    /// An object on the head chain does not decode as a snapshot, or
    /// is not the snapshot its key names.
    UndecodableSnapshot {
        /// The key it was read from.
        key: String,
    },
    /// The head chain does not reach the folded head: a generation
    /// is skipped, a parent is missing, or the chain forks away from
    /// the folded head.
    HeadChainBroken {
        /// The generation at which the walk broke.
        generation: u64,
    },
}

impl fmt::Display for ReconcileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Run(error) => write!(f, "fold: {error}"),
            Self::Seal(error) => write!(f, "seal: {error}"),
            Self::MissingSnapshot { key } => write!(f, "head snapshot {key} is missing"),
            Self::UndecodableSnapshot { key } => {
                write!(f, "object {key} is not the snapshot its key names")
            }
            Self::HeadChainBroken { generation } => {
                write!(f, "sidecar head chain breaks at generation {generation}")
            }
        }
    }
}

impl std::error::Error for ReconcileError {}

/// One reconcile pass over one scope (H3 §4, steps 1–4 in order).
///
/// `head` is the scope's current #9114 sidecar head as the caller
/// read it, or `None` when the caller has no head to offer (steps
/// 2–4 still run). `signer` and `key` sign a seal when step 3 fires.
///
/// # Errors
///
/// [`ReconcileError`]; every transaction committed before it stands.
#[allow(clippy::too_many_arguments)]
pub fn reconcile(
    store: &mut impl ScopeStore,
    bucket: &mut impl BucketPut,
    namespace: &str,
    tenant_scope: &str,
    head: Option<&SidecarHeadV1>,
    signer: &str,
    key: &SigningKey,
    dispatch: &ProfileDispatch,
    config: &ReconcileConfig,
) -> Result<ReconcileOutcome, ReconcileError> {
    let layout = Layout::new(namespace, tenant_scope);
    let mut outcome = ReconcileOutcome::default();

    // Step 1: missed snapshots, walked back from the sidecar head.
    if let Some(head) = head {
        let missing = missed_snapshots(store, bucket, &layout, head)?;
        if !missing.is_empty() {
            let done = run(
                store,
                namespace,
                tenant_scope,
                &missing,
                MAX_CHUNK,
                dispatch,
            )
            .map_err(ReconcileError::Run)?;
            outcome.snapshots_folded = done.folded;
            outcome.signals += done.signals;
            if outcome.rejected.is_none() {
                outcome.rejected = done.rejected;
            }
        }
    }

    // Step 2: missed tombstones, listed from the bucket.
    let (candidates, skipped, behind) = missed_tombstones(store, bucket, &layout);
    outcome.skipped = skipped;
    outcome.behind_cursor = behind;
    if !candidates.is_empty() {
        let done = run(
            store,
            namespace,
            tenant_scope,
            &candidates,
            MAX_CHUNK,
            dispatch,
        )
        .map_err(ReconcileError::Run)?;
        outcome.tombstones_folded = done.folded;
        outcome.signals += done.signals;
        if outcome.rejected.is_none() {
            outcome.rejected = done.rejected;
        }
    }

    // Step 3: seal when the unsealed records pass the threshold.
    let unsealed = store.load().map_or(0, |state| state.unsealed().len());
    if unsealed >= config.seal_threshold_records.max(1) {
        match seal_scope(store, bucket, signer, key) {
            Ok(sealed) => outcome.sealed = sealed,
            Err(SealError::Divergence { key }) => {
                outcome.divergence = Some(Divergence::SealManifest { key });
            }
            Err(error) => return Err(ReconcileError::Seal(error)),
        }
    }

    // Step 4: audit at the latest sealed manifest.
    if let Some(epoch) = store
        .load()
        .and_then(|state| state.previous().map(|previous| previous.epoch))
    {
        match rebuild(bucket, namespace, tenant_scope, Some(epoch), dispatch) {
            Ok(rebuilt) => {
                let folded = folded_records(bucket, &rebuilt.chain, dispatch);
                let findings = audit(&rebuilt.rows, &folded);
                outcome.audit = Some(AuditOutcome {
                    epoch,
                    findings: findings.len(),
                });
                if !findings.is_empty() && outcome.divergence.is_none() {
                    outcome.divergence = Some(Divergence::Traceability {
                        findings: findings.len(),
                    });
                }
            }
            Err(error) => {
                if outcome.divergence.is_none() {
                    outcome.divergence = Some(Divergence::Rebuild(error));
                }
            }
        }
    }

    Ok(outcome)
}

/// The snapshots between the folded head and the sidecar `head`,
/// in fold (generation) order; empty when the head is not above the
/// folded head.
fn missed_snapshots(
    store: &impl ScopeStore,
    bucket: &impl BucketPut,
    layout: &Layout,
    head: &SidecarHeadV1,
) -> Result<Vec<FoldRecord>, ReconcileError> {
    let state: Option<ScopeState> = store.load();
    let cursor = state.as_ref().map(ScopeState::cursor);
    let folded_generation = cursor.as_ref().and_then(|cursor| cursor.head_generation);
    let folded_head_id = cursor.and_then(|cursor| cursor.head_snapshot_id);
    if folded_generation.is_some_and(|folded| head.generation <= folded) {
        return Ok(Vec::new());
    }
    let first_missing = folded_generation.map_or(0, |folded| folded + 1);

    let mut chain = Vec::new();
    let mut id = head.snapshot_id;
    let mut generation = head.generation;
    loop {
        let key = layout.snapshot_key(&id);
        let bytes = bucket
            .get(&key)
            .ok_or_else(|| ReconcileError::MissingSnapshot { key: key.clone() })?;
        let envelope = FoldRecord::decode(&bytes, true)
            .and_then(|record| match record {
                FoldRecord::Snapshot(envelope) => Some(envelope),
                FoldRecord::Tombstone(_) => None,
            })
            .filter(|envelope| envelope.snapshot_id().ok() == Some(id))
            .ok_or(ReconcileError::UndecodableSnapshot { key })?;
        if envelope.body.generation != generation {
            return Err(ReconcileError::HeadChainBroken { generation });
        }
        let parent = envelope.body.parent_snapshot_id;
        chain.push(FoldRecord::Snapshot(envelope));
        if generation == first_missing {
            // The oldest missing snapshot must chain onto the folded
            // head (or be the genesis, when nothing is folded).
            let expected_parent = folded_head_id;
            if parent != expected_parent {
                return Err(ReconcileError::HeadChainBroken { generation });
            }
            break;
        }
        let Some(parent_id) = parent else {
            return Err(ReconcileError::HeadChainBroken { generation });
        };
        id = parent_id;
        generation -= 1;
    }
    chain.reverse();
    Ok(chain)
}

/// The scope's listed tombstones, split into those that may still
/// fold (in fold order), the count already folded, and those left
/// behind the cursor for their producers to re-issue.
fn missed_tombstones(
    store: &impl ScopeStore,
    bucket: &impl BucketPut,
    layout: &Layout,
) -> (Vec<FoldRecord>, usize, Vec<BehindCursor>) {
    let state: Option<ScopeState> = store.load();
    let mut listed: Vec<FoldRecord> = bucket
        .list(&layout.tombstones_prefix())
        .iter()
        .filter_map(|key| bucket.get(key))
        .filter_map(|bytes| FoldRecord::decode(&bytes, false))
        .collect();
    listed.sort_by_key(FoldRecord::order);

    let mut candidates = Vec::new();
    let mut skipped = 0;
    let mut behind = Vec::new();
    for record in listed {
        let order = record.order();
        let Ok(id) = record.id() else { continue };
        let folded = state
            .as_ref()
            .and_then(|state| state.folded().get(&order))
            == Some(&id);
        if folded {
            skipped += 1;
        } else if state
            .as_ref()
            .and_then(ScopeState::epoch)
            .is_some_and(|last| order <= last)
        {
            behind.push(BehindCursor { order, id });
        } else {
            candidates.push(record);
        }
    }
    (candidates, skipped, behind)
}

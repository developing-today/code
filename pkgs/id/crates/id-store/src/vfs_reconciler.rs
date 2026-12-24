//! Reconciling one scope's projection with its bucket (#18489,
//! fourth slice).
//!
//! Design of record: `doc/2026-11-25T01-18-12Z_design_atlas_vfs_h3_harvester_seam_14179/note.md`
//! (H3, #14179), §4. The reconciler is the projector's measuring
//! stick: notifications can be lost, so on a timer (default every
//! five minutes, [`RECONCILE_INTERVAL`]) and after any rejected
//! record it re-derives what the bucket holds that the scope has not
//! folded, folds it, seals when due, and audits the result:
//!
//! 1. **Missed snapshots.** The snapshot with the greatest
//!    generation under the scope's snapshot prefix is the chain
//!    head. If its generation is above the cursor's
//!    `head_generation`, walk `parent_snapshot_id` back from the
//!    head to the folded head to find the missing snapshots. A walk
//!    that cannot reach the folded head is a broken chain and stops
//!    the pass before anything folds.
//! 2. **Missed tombstones.** List the scope's tombstone prefix.
//!    Any not yet folded whose order follows the cursor is folded
//!    together with the missed snapshots, in one fold order. So a
//!    pass that catches up on several generations ends with the
//!    same rows as a pass after each of them: a tombstone issued
//!    against generation 3 folds before snapshot 4 moves the cursor
//!    past it (#29406). Report any unfolded tombstone whose order is
//!    at or before the cursor the pass started from: it can no
//!    longer fold, so its producer must re-issue it (H3 §2).
//! 3. **Seal.** If the unsealed records reach the H2 §4.4 record
//!    threshold ([`DEFAULT_SEAL_THRESHOLD`]), seal a generation
//!    (§4.1, via [`seal_scope`]).
//! 4. **Audit.** Rebuild the scope from the bucket at the latest
//!    sealed manifest (H2 §5, without the swap). The serving rows'
//!    digest must equal the rebuilt projection — which the rebuild
//!    itself checks against the manifest's `projection` — and the
//!    §5.2 traceability audit over the sealed chain must find no
//!    problems. Either failure is a divergence (§6): the pass
//!    reports it and never edits rows by hand; a rebuild-and-swap
//!    by the operator is the recovery.
//!
//! A pass that finds nothing to do reports an empty outcome and
//! writes nothing.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::time::Duration;

use ed25519_dalek::SigningKey;
use id_core::hash_profile::ProfileDispatch;

use crate::sidecar_snapshot::{SidecarEnvelopeV1, SnapshotId};
use crate::vfs_manifest::{EpochKey, Layout};
use crate::vfs_projector::{
    AuditFinding, BucketPut, FoldRecord, RunError, ScopeState, ScopeStore, SealError, audit,
    folded_records, run, seal_scope,
};
use crate::vfs_rebuild::{BucketObjects, rebuild};
use crate::vfs_rows::projection_digest;

/// How often the reconciler runs per scope by default (H3 §4).
pub const RECONCILE_INTERVAL: Duration = Duration::from_secs(5 * 60);

/// The H2 §4.4 record threshold at which a generation seals.
pub const DEFAULT_SEAL_THRESHOLD: usize = 1_000;

/// Reconciler settings for one scope.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReconcileConfig {
    /// Seal once this many records sit unsealed (H2 §4.4's N).
    pub seal_threshold: usize,
}

impl Default for ReconcileConfig {
    fn default() -> Self {
        Self {
            seal_threshold: DEFAULT_SEAL_THRESHOLD,
        }
    }
}

/// A record the bucket holds that can no longer fold (H3 §4 step 2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BehindCursor {
    /// The record's id, in text form.
    pub id: String,
    /// The record's fold position.
    pub order: EpochKey,
}

/// How the §4 step-4 audit ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuditOutcome {
    /// No generation has sealed yet; there is nothing to audit
    /// against.
    NoSealedManifest,
    /// The serving rows equal the sealed manifest's projection and
    /// the §5.2 audit is clean.
    Match,
    /// The bucket and the serving tables disagree (§6). The detail
    /// names the first difference found; no rows were edited.
    Divergence {
        /// What diverged.
        detail: String,
    },
}

/// What one reconcile pass did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReconcileReport {
    /// Missed snapshots folded.
    pub snapshots_folded: usize,
    /// Missed tombstones folded.
    pub tombstones_folded: usize,
    /// Signals queued by the records this pass folded.
    pub signals: usize,
    /// Unfolded records at or before the cursor, reported for
    /// re-issue (step 2).
    pub behind_cursor: Vec<BehindCursor>,
    /// The generation sealed in step 3, if one sealed.
    pub sealed: Option<EpochKey>,
    /// The step-4 audit's outcome.
    pub audit: AuditOutcome,
}

/// Why a reconcile pass stopped. Work committed before the failure
/// stands, as with a batch fold (§6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReconcileError {
    /// The snapshot chain in the bucket does not reach the folded
    /// head: a snapshot object is missing or the parent links fork.
    BrokenChain {
        /// The generation the walk started from.
        head_generation: u64,
    },
    /// A fold transaction failed.
    Run(RunError),
    /// The seal failed (§4.1).
    Seal(SealError),
}

impl fmt::Display for ReconcileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BrokenChain { head_generation } => {
                write!(
                    f,
                    "snapshot chain from generation {head_generation} does not reach the folded head"
                )
            }
            Self::Run(error) => write!(f, "fold: {error}"),
            Self::Seal(error) => write!(f, "seal: {error}"),
        }
    }
}

impl std::error::Error for ReconcileError {}

/// Runs one reconcile pass over the scope `store` holds (H3 §4).
///
/// # Errors
///
/// [`ReconcileError`]; chunks committed before it stand.
pub fn reconcile(
    store: &mut impl ScopeStore,
    bucket: &mut impl BucketPut,
    namespace: &str,
    tenant_scope: &str,
    config: ReconcileConfig,
    dispatch: &ProfileDispatch,
    signer: &str,
    key: &SigningKey,
) -> Result<ReconcileReport, ReconcileError> {
    let layout = Layout::new(namespace, tenant_scope);
    let mut report = ReconcileReport {
        snapshots_folded: 0,
        tombstones_folded: 0,
        signals: 0,
        behind_cursor: Vec::new(),
        sealed: None,
        audit: AuditOutcome::NoSealedManifest,
    };

    // Steps 1 and 2: the missed snapshots, walked back from the chain
    // head, and the missed tombstones, folded together in fold order.
    // The tombstones behind the cursor are reported, never folded.
    let mut missed = missed_snapshots(store, bucket, &layout)?;
    let (foldable, behind) = missed_tombstones(store, bucket, &layout);
    report.behind_cursor = behind;
    missed.extend(foldable);
    missed.sort_by_key(FoldRecord::order);
    let mut rest = missed.as_slice();
    while !rest.is_empty() {
        let outcome = run(store, namespace, tenant_scope, rest, rest.len(), dispatch)
            .map_err(ReconcileError::Run)?;
        let done = outcome.folded.saturating_add(outcome.skipped);
        let (seen, left) = rest.split_at(done.min(rest.len()));
        let tombstones = seen
            .iter()
            .filter(|record| matches!(record, FoldRecord::Tombstone(_)))
            .count()
            .min(outcome.folded);
        report.tombstones_folded = report.tombstones_folded.saturating_add(tombstones);
        report.snapshots_folded = report
            .snapshots_folded
            .saturating_add(outcome.folded.saturating_sub(tombstones));
        report.signals = report.signals.saturating_add(outcome.signals);
        // A rejected tombstone must not hold back the snapshots after
        // it: step over it, and a later pass reports it as behind the
        // cursor. A rejected snapshot stops the fold, because every
        // later record builds on it.
        rest = match left {
            [FoldRecord::Tombstone(_), after @ ..] if outcome.rejected.is_some() => after,
            _ => &[],
        };
    }

    // Step 3: seal when the unsealed records reach the threshold.
    let unsealed = store.load().map_or(0, |state| state.unsealed().len());
    if unsealed >= config.seal_threshold.max(1) {
        report.sealed = seal_scope(store, bucket, signer, key)
            .map_err(ReconcileError::Seal)?
            .map(|sealed| sealed.epoch);
    }

    // Step 4: audit against the latest sealed manifest.
    report.audit = audit_scope(store, bucket, namespace, tenant_scope, dispatch);
    Ok(report)
}

/// The snapshots the bucket's chain holds past the folded head, in
/// generation order (step 1).
fn missed_snapshots(
    store: &impl ScopeStore,
    bucket: &impl BucketObjects,
    layout: &Layout,
) -> Result<Vec<FoldRecord>, ReconcileError> {
    let state = store.load();
    let cursor = state.as_ref().map(ScopeState::cursor);
    let folded_generation = cursor.as_ref().and_then(|cursor| cursor.head_generation);
    let folded_head: Option<String> = cursor
        .as_ref()
        .and_then(|cursor| cursor.head_snapshot_id)
        .map(|id: SnapshotId| id.content_id().to_string());

    let mut by_id: BTreeMap<String, SidecarEnvelopeV1> = BTreeMap::new();
    for object_key in bucket.list(&layout.snapshots_prefix()) {
        let Some(bytes) = bucket.get(&object_key) else {
            continue;
        };
        let Ok(envelope) = SidecarEnvelopeV1::decode(&bytes) else {
            continue;
        };
        let Ok(id) = envelope.snapshot_id() else {
            continue;
        };
        by_id.insert(id.content_id().to_string(), envelope);
    }
    let Some((head_id, head)) = by_id
        .iter()
        .max_by_key(|(_, envelope)| envelope.body.generation)
    else {
        return Ok(Vec::new());
    };
    if folded_generation.is_some_and(|folded| head.body.generation <= folded) {
        return Ok(Vec::new());
    }
    let head_generation = head.body.generation;

    // Walk parents back from the head until the folded head (or
    // genesis, when nothing has folded). Track visited snapshot IDs
    // so a cyclic parent chain fails closed as `BrokenChain` rather
    // than looping until OOM.
    let mut visited: BTreeSet<String> = BTreeSet::new();
    visited.insert(head_id.clone());
    let mut missing: Vec<SidecarEnvelopeV1> = Vec::new();
    let mut current = head.clone();
    loop {
        let parent = current.body.parent_snapshot_id;
        missing.push(current);
        match parent {
            None => {
                if folded_head.is_some() {
                    return Err(ReconcileError::BrokenChain { head_generation });
                }
                break;
            }
            Some(parent_id) => {
                let parent_text = parent_id.content_id().to_string();
                if folded_head.as_deref() == Some(parent_text.as_str()) {
                    break;
                }
                if !visited.insert(parent_text.clone()) {
                    return Err(ReconcileError::BrokenChain { head_generation });
                }
                let Some(parent_envelope) = by_id.get(&parent_text) else {
                    return Err(ReconcileError::BrokenChain { head_generation });
                };
                current = parent_envelope.clone();
            }
        }
    }
    // The walk pushed head-first and stopped before the folded
    // head, so reversing gives exactly the missing snapshots in
    // generation order.
    missing.reverse();
    missing.sort_by_key(|envelope| envelope.body.generation);
    Ok(missing
        .into_iter()
        .filter(|envelope| folded_generation.is_none_or(|folded| envelope.body.generation > folded))
        .map(FoldRecord::Snapshot)
        .collect())
}

/// The tombstones the bucket holds that the scope has not folded:
/// the foldable ones in fold order, and the ones behind the cursor
/// to report (step 2).
fn missed_tombstones(
    store: &impl ScopeStore,
    bucket: &impl BucketObjects,
    layout: &Layout,
) -> (Vec<FoldRecord>, Vec<BehindCursor>) {
    let state = store.load();
    let folded_ids: BTreeSet<String> = state
        .as_ref()
        .map(|state| state.folded().values().cloned().collect())
        .unwrap_or_default();
    let epoch = state.as_ref().and_then(ScopeState::epoch);

    let mut foldable: Vec<FoldRecord> = Vec::new();
    let mut behind: Vec<BehindCursor> = Vec::new();
    for object_key in bucket.list(&layout.tombstones_prefix()) {
        let Some(bytes) = bucket.get(&object_key) else {
            continue;
        };
        let Some(record) = FoldRecord::decode(&bytes, false) else {
            continue;
        };
        let Ok(id) = record.id() else { continue };
        if folded_ids.contains(&id) {
            continue;
        }
        let order = record.order();
        if epoch.is_some_and(|last| order <= last) {
            behind.push(BehindCursor { id, order });
        } else {
            foldable.push(record);
        }
    }
    foldable.sort_by_key(FoldRecord::order);
    behind.sort_by_key(|record| record.order);
    (foldable, behind)
}

/// Step 4: rebuild at the latest sealed manifest and compare.
fn audit_scope(
    store: &impl ScopeStore,
    bucket: &impl BucketObjects,
    namespace: &str,
    tenant_scope: &str,
    dispatch: &ProfileDispatch,
) -> AuditOutcome {
    let Some(state) = store.load() else {
        return AuditOutcome::NoSealedManifest;
    };
    let Some(previous) = state.previous() else {
        return AuditOutcome::NoSealedManifest;
    };
    let at = previous.epoch;
    // The rebuild checks its own digest against the manifest's
    // projection; any failure means the bucket no longer
    // reproduces the sealed generation.
    let rebuilt = match rebuild(bucket, namespace, tenant_scope, Some(at), dispatch) {
        Ok(rebuilt) => rebuilt,
        Err(error) => {
            return AuditOutcome::Divergence {
                detail: format!("rebuild at {} failed: {error}", at.to_text()),
            };
        }
    };
    // The serving rows at the sealed epoch are the state's rows
    // only when nothing folded after the seal; when more has
    // folded, the sealed-epoch comparison is the rebuild's own,
    // already done above. Compare digests when the state stands
    // exactly at the sealed epoch.
    if state.epoch() == Some(at) {
        let serving = projection_digest(&state.rows());
        if serving != rebuilt.projection {
            return AuditOutcome::Divergence {
                detail: format!(
                    "serving projection {} rows {} differs from the sealed manifest's {} rows {}",
                    serving.digest,
                    serving.rows,
                    rebuilt.projection.digest,
                    rebuilt.projection.rows
                ),
            };
        }
    }
    let folded = folded_records(bucket, &rebuilt.chain, dispatch);
    let findings: Vec<AuditFinding> = audit(&rebuilt.rows, &folded);
    if let Some(first) = findings.first() {
        return AuditOutcome::Divergence {
            detail: format!(
                "traceability audit: {} finding(s), first {} on {}",
                findings.len(),
                first.problem.token(),
                first.locator
            ),
        };
    }
    AuditOutcome::Match
}

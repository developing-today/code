//! Ordered lifecycle hooks around the fixed admission gate
//! (issue #10192, slice 9110-06; design:
//! `doc/2026-11-13T03-40-00Z_design_id-atlas-summit/crosscut/versioned-design.md`,
//! "Operation pipeline (mandatory ordering)").
//!
//! The fixed gate itself lives in `id_core::admission_gate`: every
//! retained-data admission — local or remote — passes its signature,
//! validation, signer-binding, tenant-authorization and policy
//! checks, and the only artifact of acceptance is an
//! [`AdmissionReceipt`]. This module is the lifecycle the design
//! wraps around that gate, in the design's mandatory order:
//!
//! 1. **Gate** — [`AdmissionGate::admit`] runs first; no hook runs
//!    for an envelope the gate refused, and no hook can weaken or
//!    skip a gate check.
//! 2. **Replay / idempotency** — an [`OperationLedger`] binds each
//!    operation ID to exactly one envelope. Re-presenting a
//!    committed operation resolves as
//!    [`PipelineOutcome::AlreadyCommitted`] (the caller resolves by
//!    readback, per the design); re-presenting the ID with a
//!    different envelope is a replay rejection.
//! 3. **Prepare hooks** — deterministically ordered (phase order,
//!    then configured priority, then stable registration ID). A
//!    prepare hook sees only the validated, immutable input (the
//!    receipt, the envelope, the authenticated context and the
//!    annotations earlier hooks returned) and may proceed, veto, or
//!    return namespaced, non-authoritative annotations bounded by
//!    the hook budget. It cannot mutate signed bytes or authority:
//!    the input is shared references all the way down.
//! 4. **Commit-time reauthorization** — immediately before the
//!    commit step, the injected [`Reauthorizer`] judges the receipt
//!    against the *current* policy revision. Revocation that landed
//!    while prepare hooks ran rejects the commit.
//! 5. **Commit** — the caller's commit closure runs inside the
//!    declared ordering scope. A commit failure leaves the ledger
//!    entry `Admitted` — the outcome is unknown, the operation is
//!    resumable, and a retry re-enters at the prepare cursor with
//!    reauthorization first. Nothing claims a rollback.
//! 6. **Outbox hooks** — post-commit delivery is at least once,
//!    keyed by a stable event ID (envelope digest + hook ID).
//!    Failures are recorded in the [`OutboxJournal`] as pending and
//!    retried by stable ID via [`AdmissionPipeline::retry_outbox`];
//!    a delivery failure never reports committed state as rolled
//!    back.
//!
//! Same-operation reentrancy is rejected: a hook that re-enters the
//! pipeline for the operation currently in flight gets
//! [`LifecycleRejection::ReentrantOperation`]. A hook instead
//! requests a separate queued operation — with a fresh operation
//! ID — through the [`FollowUpSink`] in its input; the requests are
//! returned in the outcome for the caller to submit as new runs.
//!
//! The per-crate ingress wiring (routing `id-events` and `id-sync`
//! retained-data paths through this pipeline) and the live policy
//! epoch source are the follow-on slices of #10192; this module is
//! the engine they share, placed in `id-store` because both crates
//! already depend on it.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, MAX_CONTEXT_BYTES,
};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{Envelope, EnvelopeId, PayloadId};

/// Maximum annotations one prepare hook may return per operation.
pub const MAX_ANNOTATIONS_PER_HOOK: usize = 8;

/// Maximum total annotation value bytes one prepare hook may
/// return per operation.
pub const MAX_ANNOTATION_BYTES_PER_HOOK: usize = 1024;

/// Maximum annotations accumulated across all prepare hooks for
/// one operation.
pub const MAX_ANNOTATIONS_TOTAL: usize = 64;

fn checked_label(field: &'static str, text: &str) -> Result<(), LifecycleRejection> {
    if !text.is_empty()
        && text.len() <= MAX_CONTEXT_BYTES
        && text.bytes().all(|byte| byte.is_ascii_graphic())
    {
        Ok(())
    } else {
        Err(LifecycleRejection::InvalidLabel {
            field,
            problem: "is not 1 to 255 visible ASCII characters",
        })
    }
}

/// A stable operation identity, bound by the caller before
/// admission (design step 2: caller, tenant, peer, operation ID and
/// the immutable signed envelope are bound together). The ledger
/// binds an operation ID to exactly one envelope ID for its whole
/// life.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OperationId(String);

impl OperationId {
    /// A validated operation ID.
    ///
    /// # Errors
    ///
    /// [`LifecycleRejection::InvalidLabel`] when the ID is empty,
    /// over [`MAX_CONTEXT_BYTES`], or not visible ASCII.
    pub fn new(id: impl Into<String>) -> Result<Self, LifecycleRejection> {
        let id = id.into();
        checked_label("operation_id", &id)?;
        Ok(Self(id))
    }

    /// The ID text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for OperationId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Immutable transport and event-author claims carried by an adapter
/// whose authentication gate is external to the signed-envelope gate.
/// Ordinary envelope admissions use the empty value.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AdmissionClaims {
    peer_id: String,
    binding_id: String,
    topic: String,
    peer_key: Option<[u8; 32]>,
    author_keys: Vec<[u8; 32]>,
}

impl AdmissionClaims {
    /// Validated Bridge claims. Author keys are sorted and deduplicated
    /// so hook and reauthorization inputs have a stable order.
    pub fn bridge(
        peer_id: impl Into<String>,
        binding_id: impl Into<String>,
        topic: impl Into<String>,
        peer_key: Option<[u8; 32]>,
        mut author_keys: Vec<[u8; 32]>,
    ) -> Result<Self, LifecycleRejection> {
        let peer_id = peer_id.into();
        let binding_id = binding_id.into();
        let topic = topic.into();
        checked_label("bridge_peer_id", &peer_id)?;
        checked_label("bridge_binding_id", &binding_id)?;
        checked_label("bridge_topic", &topic)?;
        author_keys.sort_unstable();
        author_keys.dedup();
        Ok(Self {
            peer_id,
            binding_id,
            topic,
            peer_key,
            author_keys,
        })
    }

    /// Authenticated Bridge peer identity, empty for ordinary envelope admissions.
    #[must_use]
    pub fn peer_id(&self) -> &str {
        &self.peer_id
    }

    /// Tenant/binding scope the receipt was verified for.
    #[must_use]
    pub fn binding_id(&self) -> &str {
        &self.binding_id
    }

    /// Verified Bridge receive leg.
    #[must_use]
    pub fn topic(&self) -> &str {
        &self.topic
    }

    /// Peer key when the transport peer is key-addressed.
    #[must_use]
    pub fn peer_key(&self) -> Option<&[u8; 32]> {
        self.peer_key.as_ref()
    }

    /// Sorted, deduplicated event-author keys from the verified batch.
    #[must_use]
    pub fn author_keys(&self) -> &[[u8; 32]] {
        &self.author_keys
    }
}

/// A hook's stable registration ID. Hook order within a phase is
/// (priority, registration ID), so IDs are part of the
/// deterministic trace.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct HookId(String);

impl HookId {
    /// A validated hook ID.
    ///
    /// # Errors
    ///
    /// [`LifecycleRejection::InvalidLabel`] when the ID is empty,
    /// over [`MAX_CONTEXT_BYTES`], or not visible ASCII.
    pub fn new(id: impl Into<String>) -> Result<Self, LifecycleRejection> {
        let id = id.into();
        checked_label("hook_id", &id)?;
        Ok(Self(id))
    }

    /// The ID text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for HookId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A namespaced, non-authoritative annotation returned by a
/// prepare hook. Annotations never change acceptance: the pipeline
/// validates that the namespace is the hook's own registered
/// namespace and that the hook stayed inside its budget, and the
/// commit step receives them as data, not authority. Persisted
/// enrichment is a distinct derived object through a new full
/// admission (design step 4); an annotation is not that object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Annotation {
    namespace: String,
    key: String,
    value: Vec<u8>,
}

impl Annotation {
    /// An annotation under `namespace` (which must be the
    /// returning hook's registered namespace; the pipeline checks).
    ///
    /// # Errors
    ///
    /// [`LifecycleRejection::InvalidLabel`] when the namespace or
    /// key is empty, over [`MAX_CONTEXT_BYTES`], or not visible
    /// ASCII.
    pub fn new(
        namespace: impl Into<String>,
        key: impl Into<String>,
        value: Vec<u8>,
    ) -> Result<Self, LifecycleRejection> {
        let namespace = namespace.into();
        let key = key.into();
        checked_label("annotation namespace", &namespace)?;
        checked_label("annotation key", &key)?;
        Ok(Self {
            namespace,
            key,
            value,
        })
    }

    /// The annotation's namespace.
    #[must_use]
    pub fn namespace(&self) -> &str {
        &self.namespace
    }

    /// The annotation's key within its namespace.
    #[must_use]
    pub fn key(&self) -> &str {
        &self.key
    }

    /// The annotation's value bytes.
    #[must_use]
    pub fn value(&self) -> &[u8] {
        &self.value
    }
}

/// What a prepare hook decided. A veto is final for this attempt:
/// no commit runs, and the ledger records the operation rejected
/// so a later retry starts the lifecycle from the top.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PrepareDecision {
    /// Continue to the next hook (or to reauthorization).
    Proceed,
    /// Continue, appending these annotations (validated against
    /// the hook's namespace and budget by the pipeline).
    Annotate(Vec<Annotation>),
    /// Refuse the operation before commit.
    Veto {
        /// Why the hook refused, recorded in the rejection.
        reason: String,
    },
}

/// A follow-up operation a hook requested: a separate queued
/// operation with a fresh operation ID, submitted by the caller
/// as a new pipeline run (design: "a callback can request a
/// separate queued operation with a fresh ID").
#[derive(Debug, Clone)]
pub struct QueuedOperation {
    /// The fresh operation ID for the follow-up.
    pub operation_id: OperationId,
    /// The follow-up's signed envelope (admitted fresh, through
    /// the full gate, when submitted).
    pub envelope: Envelope,
}

/// The sink prepare hooks request follow-up operations through.
/// The pipeline records each completed hook's requests in the
/// operation ledger and hands them to the caller only after the
/// parent commits; it never executes a follow-up inline, so hook
/// execution cannot recurse into admission.
#[derive(Debug, Default)]
pub struct FollowUpSink {
    queued: Mutex<Vec<QueuedOperation>>,
}

impl FollowUpSink {
    /// Requests a follow-up operation. The operation ID must be
    /// fresh — reusing the in-flight operation's ID is rejected
    /// when the caller submits it, by the reentrancy guard and
    /// the ledger binding.
    pub fn request(&self, operation_id: OperationId, envelope: Envelope) {
        self.queued
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(QueuedOperation {
                operation_id,
                envelope,
            });
    }

    fn drain(&self) -> Vec<QueuedOperation> {
        std::mem::take(
            &mut *self
                .queued
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
        )
    }

    fn snapshot(&self) -> Vec<QueuedOperation> {
        self.queued
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    fn from_queued(queued: Vec<QueuedOperation>) -> Self {
        Self {
            queued: Mutex::new(queued),
        }
    }
}

/// The immutable input a prepare hook sees: the gate's receipt
/// (proof the configured admission gate passed), the admitted envelope
/// or canonical transport descriptor, the authenticated context, the
/// adapter claims when present, and the annotations earlier hooks in
/// this run returned. Everything is a shared reference — a hook
/// cannot mutate signed bytes, the receipt, or another hook's
/// annotations.
pub struct PrepareInput<'a> {
    /// The operation being admitted.
    pub operation_id: &'a OperationId,
    /// Proof the fixed gate admitted this envelope.
    pub receipt: &'a AdmissionReceipt,
    /// The admitted envelope (immutable).
    pub envelope: &'a Envelope,
    /// The authenticated tenant/scope context.
    pub context: &'a AdmissionContext,
    /// Verified transport and event-author claims for an adapter-backed
    /// carrier; empty for ordinary signed-envelope admissions.
    pub claims: &'a AdmissionClaims,
    /// Annotations returned by earlier prepare hooks, in hook
    /// order (read-only).
    pub annotations: &'a [Annotation],
    /// Where follow-up operations are requested.
    pub follow_ups: &'a FollowUpSink,
}

/// A prepare hook (design step 4). Implementations must be
/// deterministic for a given input: the same validated input in
/// the same order must produce the same decision, because the
/// admission trace is replayed by the model oracle.
pub trait PrepareHook: Send + Sync {
    /// The hook's stable registration ID.
    fn id(&self) -> &HookId;
    /// The hook's registered namespace; annotations outside it
    /// are a contract violation.
    fn namespace(&self) -> &str;
    /// Configured priority; lower runs earlier. Ties break on
    /// the registration ID.
    fn priority(&self) -> i32 {
        0
    }
    /// Judges the validated input.
    fn prepare(&self, input: &PrepareInput<'_>) -> PrepareDecision;
}

/// The post-commit delivery event handed to outbox hooks. The
/// `event_id` is stable for the (envelope, hook) pair, so
/// at-least-once redelivery is deduplicated by the receiver on
/// that ID.
#[derive(Debug, Clone)]
pub struct OutboxEvent {
    /// Stable event ID: `<envelope digest hex>:<hook id>`.
    pub event_id: String,
    /// The committed operation.
    pub operation_id: OperationId,
    /// The committed envelope's identity.
    pub envelope_id: EnvelopeId,
    /// The gate receipt for the committed admission.
    pub receipt: AdmissionReceipt,
    /// The annotations the prepare phase produced.
    pub annotations: Vec<Annotation>,
}

/// An outbox hook (design step 7): post-commit delivery, retried
/// by stable event ID. Returning `Err` records the delivery as
/// pending in the journal; it never un-commits the operation.
pub trait OutboxHook: Send + Sync {
    /// The hook's stable registration ID.
    fn id(&self) -> &HookId;
    /// Configured priority; lower delivers earlier. Ties break
    /// on the registration ID.
    fn priority(&self) -> i32 {
        0
    }
    /// Delivers the event.
    ///
    /// # Errors
    ///
    /// A human-readable failure reason; the delivery is recorded
    /// pending and retried by [`AdmissionPipeline::retry_outbox`].
    fn deliver(&self, event: &OutboxEvent) -> Result<(), String>;
}

/// Commit-time reauthorization seam (design step 5). The pipeline
/// calls [`Self::reauthorize`] immediately before the commit step,
/// so policy that was revoked while prepare hooks ran rejects the
/// commit. [`Self::policy_epoch`] is the current policy
/// revision/epoch, recorded in the outcome for audit.
pub trait Reauthorizer: Send + Sync {
    /// The current policy revision/epoch.
    fn policy_epoch(&self) -> u64;
    /// Judges the admitted receipt against current policy.
    ///
    /// # Errors
    ///
    /// [`AdmissionRejection`] when current policy no longer
    /// authorizes this admission (revoked signer, narrowed tenant
    /// scope, superseded acceptance).
    fn reauthorize(
        &self,
        receipt: &AdmissionReceipt,
        context: &AdmissionContext,
    ) -> Result<(), AdmissionRejection>;
}

/// Where an operation sits in its lifecycle, as the ledger
/// records it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpState {
    /// The gate admitted the envelope; commit has not completed.
    /// An entry resting here means the outcome is unknown
    /// (crash or commit failure) and the operation is resumable.
    Admitted,
    /// The commit step completed. Terminal.
    Committed,
    /// A prepare hook vetoed or reauthorization refused. The
    /// operation was never committed; a retry starts fresh.
    Rejected,
}

/// One operation's ledger record: the envelope binding, the
/// admission receipt, annotations and follow-ups requested so
/// far, and how far prepare progressed (so a resumed operation
/// continues the trace instead of restarting it).
#[derive(Debug, Clone)]
pub struct LedgerEntry {
    /// The envelope this operation ID is bound to.
    pub envelope_id: EnvelopeId,
    /// The gate receipt from admission.
    pub receipt: AdmissionReceipt,
    /// Annotations accumulated by completed prepare hooks.
    pub annotations: Vec<Annotation>,
    /// Follow-up operations requested by completed prepare hooks.
    /// These are returned to the caller only after the parent commits.
    pub follow_ups: Vec<QueuedOperation>,
    /// Index of the next prepare hook to run.
    pub prepare_cursor: usize,
    /// Follow-up operations requested by completed prepare hooks.
    /// Retained while admitted so commit retries do not lose them.
    pub follow_ups: Vec<QueuedOperation>,
    /// The lifecycle state.
    pub state: OpState,
}

/// The operation ledger: replay/idempotency state for the
/// pipeline (design steps 3 and 6). Implementations must make
/// the binding durable before the pipeline's first use in
/// production wiring; the shipped in-memory implementation is
/// for tests and single-process adapters.
pub trait OperationLedger: Send + Sync {
    /// The entry recorded for `operation_id`, if any.
    fn entry(&self, operation_id: &OperationId) -> Option<LedgerEntry>;
    /// Records (insert or replace) the entry for `operation_id`.
    fn record(&self, operation_id: OperationId, entry: LedgerEntry);
}

/// In-memory [`OperationLedger`].
#[derive(Debug, Default)]
pub struct MemoryOperationLedger {
    entries: Mutex<BTreeMap<OperationId, LedgerEntry>>,
}

impl MemoryOperationLedger {
    /// An empty ledger.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

impl OperationLedger for MemoryOperationLedger {
    fn entry(&self, operation_id: &OperationId) -> Option<LedgerEntry> {
        self.entries
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(operation_id)
            .cloned()
    }

    fn record(&self, operation_id: OperationId, entry: LedgerEntry) {
        self.entries
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(operation_id, entry);
    }
}

/// A post-commit delivery that has not succeeded yet, recorded
/// in the [`OutboxJournal`] for retry by stable event ID.
#[derive(Debug, Clone)]
pub struct PendingDelivery {
    /// The stable event ID.
    pub event_id: String,
    /// The hook that has not accepted delivery.
    pub hook_id: HookId,
    /// The event to redeliver.
    pub event: OutboxEvent,
    /// The most recent failure reason.
    pub last_error: String,
    /// How many delivery attempts have failed.
    pub attempts: u32,
}

/// The outbox journal: pending post-commit deliveries (design
/// step 7 — record pending/quarantined failures, retry by stable
/// event ID, never report committed state as rolled back).
pub trait OutboxJournal: Send + Sync {
    /// Records or updates the pending delivery for
    /// (`event_id`, `hook_id`).
    fn record_pending(&self, pending: PendingDelivery);
    /// Every pending delivery, in stable (event ID, hook ID)
    /// order.
    ///
    /// # Errors
    ///
    /// A human-readable problem when the journal's records
    /// cannot be trusted (issue #20568): the read path surfaces
    /// corruption as an error instead of halting the process,
    /// so callers such as [`AdmissionPipeline::retry_outbox`]
    /// can fail closed without losing the corrupt record.
    fn pending(&self) -> Result<Vec<PendingDelivery>, String>;
    /// Drops the pending record after a successful delivery.
    fn clear(&self, event_id: &str, hook_id: &HookId);
}

/// In-memory [`OutboxJournal`].
#[derive(Debug, Default)]
pub struct MemoryOutboxJournal {
    pending: Mutex<BTreeMap<(String, HookId), PendingDelivery>>,
}

impl MemoryOutboxJournal {
    /// An empty journal.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

impl OutboxJournal for MemoryOutboxJournal {
    fn record_pending(&self, pending: PendingDelivery) {
        let key = (pending.event_id.clone(), pending.hook_id.clone());
        self.pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(key, pending);
    }

    fn pending(&self) -> Result<Vec<PendingDelivery>, String> {
        Ok(self
            .pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .values()
            .cloned()
            .collect())
    }

    fn clear(&self, event_id: &str, hook_id: &HookId) {
        self.pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(&(event_id.to_owned(), hook_id.clone()));
    }
}

/// Why the lifecycle refused or failed an operation. Each variant
/// is one pipeline stage; [`Self::stage`] names the stage and
/// [`Self::class`] the stable failure class the model oracle
/// compares (gate-originated failures delegate to
/// [`AdmissionRejection::class`], keeping one vocabulary).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LifecycleRejection {
    /// An operation ID, hook ID, or annotation label failed
    /// validation at construction.
    InvalidLabel {
        /// The field name.
        field: &'static str,
        /// What was wrong.
        problem: &'static str,
    },
    /// The fixed gate refused the envelope.
    Gate(AdmissionRejection),
    /// The operation ID is already bound to a different envelope,
    /// or a committed operation was re-presented as new work.
    Replay {
        /// The operation ID.
        operation_id: OperationId,
        /// What was refused.
        problem: String,
    },
    /// A hook re-entered the pipeline for the operation already
    /// in flight.
    ReentrantOperation {
        /// The operation ID.
        operation_id: OperationId,
    },
    /// A prepare hook vetoed the operation.
    Vetoed {
        /// The vetoing hook.
        hook: HookId,
        /// The hook's reason.
        reason: String,
    },
    /// A prepare hook broke its contract (foreign namespace,
    /// over-budget annotations).
    HookContract {
        /// The offending hook.
        hook: HookId,
        /// What the hook did wrong.
        problem: String,
    },
    /// Commit-time reauthorization refused the operation.
    Reauthorization(AdmissionRejection),
    /// The caller's commit step failed; the outcome is unknown
    /// and the operation stays resumable in the ledger.
    CommitFailed {
        /// The commit step's failure description.
        problem: String,
    },
    /// The durable outbox journal could not be read for a
    /// retry (issue #20568): its records are corrupt or
    /// unreadable, so no delivery was attempted and the
    /// journal's bytes are preserved for operator repair.
    OutboxUnavailable {
        /// What was wrong with the journal.
        problem: String,
    },
}

impl LifecycleRejection {
    /// The pipeline stage that produced this rejection: `input`,
    /// `gate`, `replay`, `prepare`, `reauthorize`, or `commit`.
    #[must_use]
    pub const fn stage(&self) -> &'static str {
        match self {
            Self::InvalidLabel { .. } => "input",
            Self::Gate(_) => "gate",
            Self::Replay { .. } | Self::ReentrantOperation { .. } => "replay",
            Self::Vetoed { .. } | Self::HookContract { .. } => "prepare",
            Self::Reauthorization(_) => "reauthorize",
            Self::CommitFailed { .. } => "commit",
            Self::OutboxUnavailable { .. } => "outbox",
        }
    }

    /// A stable failure class. Gate and reauthorization failures
    /// delegate to the gate's vocabulary (`bad_signature`,
    /// `unauthorized`, `policy`, …); lifecycle failures use
    /// `replay`, `reentrant`, `vetoed`, `hook_contract`, or
    /// `commit_failed`.
    #[must_use]
    pub fn class(&self) -> &'static str {
        match self {
            Self::InvalidLabel { .. } => "malformed",
            Self::Gate(rejection) | Self::Reauthorization(rejection) => rejection.class(),
            Self::Replay { .. } => "replay",
            Self::ReentrantOperation { .. } => "reentrant",
            Self::Vetoed { .. } => "vetoed",
            Self::HookContract { .. } => "hook_contract",
            Self::CommitFailed { .. } => "commit_failed",
            Self::OutboxUnavailable { .. } => "outbox_unavailable",
        }
    }
}

impl fmt::Display for LifecycleRejection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidLabel { field, problem } => {
                write!(f, "{field}: {problem}")
            }
            Self::Gate(rejection) => write!(f, "admission gate: {rejection}"),
            Self::Replay {
                operation_id,
                problem,
            } => write!(f, "operation {operation_id}: {problem}"),
            Self::ReentrantOperation { operation_id } => {
                write!(f, "operation {operation_id} is already in flight")
            }
            Self::Vetoed { hook, reason } => {
                write!(f, "prepare hook {hook} vetoed: {reason}")
            }
            Self::HookContract { hook, problem } => {
                write!(f, "prepare hook {hook} broke its contract: {problem}")
            }
            Self::Reauthorization(rejection) => {
                write!(f, "commit-time reauthorization: {rejection}")
            }
            Self::CommitFailed { problem } => {
                write!(f, "commit step failed (outcome unknown): {problem}")
            }
            Self::OutboxUnavailable { problem } => {
                write!(f, "durable outbox journal unavailable: {problem}")
            }
        }
    }
}

impl std::error::Error for LifecycleRejection {}

/// What the caller's commit step receives: the receipt, the
/// authenticated context, and the prepare phase's annotations.
/// The commit step performs the state transition inside its
/// declared transaction/ordering scope; it gets no path back to
/// the gate, the hooks, or the ledger.
pub struct CommitInput<'a> {
    /// The operation being committed.
    pub operation_id: &'a OperationId,
    /// Proof the gate admitted this envelope and reauthorization
    /// just passed.
    pub receipt: &'a AdmissionReceipt,
    /// The authenticated context.
    pub context: &'a AdmissionContext,
    /// Verified transport and event-author claims for an adapter-backed
    /// carrier; empty for ordinary signed-envelope admissions.
    pub claims: &'a AdmissionClaims,
    /// The prepare phase's annotations, in hook order.
    pub annotations: &'a [Annotation],
}

/// The result of a pipeline run.
#[derive(Debug)]
pub enum PipelineOutcome {
    /// The operation committed in this run.
    Committed {
        /// The gate receipt.
        receipt: AdmissionReceipt,
        /// The prepare phase's annotations, in hook order.
        annotations: Vec<Annotation>,
        /// Outbox hooks whose delivery is pending (recorded in
        /// the journal for retry; the commit stands).
        pending_outbox: Vec<HookId>,
        /// Follow-up operations hooks requested during this run.
        follow_ups: Vec<QueuedOperation>,
        /// The policy epoch reauthorization judged at commit.
        policy_epoch: u64,
    },
    /// The operation was already committed by an earlier run;
    /// the caller resolves by readback (design step 6). No hook
    /// ran and nothing was re-committed.
    AlreadyCommitted {
        /// The original admission's receipt.
        receipt: AdmissionReceipt,
    },
}

struct InFlightGuard<'a> {
    set: &'a Mutex<BTreeSet<OperationId>>,
    operation_id: OperationId,
}

impl Drop for InFlightGuard<'_> {
    fn drop(&mut self) {
        self.set
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(&self.operation_id);
    }
}

fn event_id_for(envelope_id: &EnvelopeId, hook_id: &HookId) -> String {
    let digest = envelope_id.content_id().digest();
    let mut hex = String::with_capacity(digest.len() * 2 + 1 + hook_id.as_str().len());
    for byte in digest {
        hex.push_str(&format!("{byte:02x}"));
    }
    hex.push(':');
    hex.push_str(hook_id.as_str());
    hex
}

/// The admission lifecycle pipeline: fixed gate, replay ledger,
/// ordered prepare hooks, commit-time reauthorization, the
/// caller's commit step, and at-least-once outbox delivery — in
/// the design's mandatory order, with no stage skippable.
pub struct AdmissionPipeline {
    gate: AdmissionGate,
    reauthorizer: Arc<dyn Reauthorizer>,
    ledger: Arc<dyn OperationLedger>,
    journal: Arc<dyn OutboxJournal>,
    prepare_hooks: Vec<Arc<dyn PrepareHook>>,
    outbox_hooks: Vec<Arc<dyn OutboxHook>>,
    in_flight: Mutex<BTreeSet<OperationId>>,
}

impl AdmissionPipeline {
    /// A pipeline over the given gate, reauthorizer, ledger and
    /// journal, with no hooks registered.
    #[must_use]
    pub fn new(
        gate: AdmissionGate,
        reauthorizer: Arc<dyn Reauthorizer>,
        ledger: Arc<dyn OperationLedger>,
        journal: Arc<dyn OutboxJournal>,
    ) -> Self {
        Self {
            gate,
            reauthorizer,
            ledger,
            journal,
            prepare_hooks: Vec::new(),
            outbox_hooks: Vec::new(),
            in_flight: Mutex::new(BTreeSet::new()),
        }
    }

    /// Registers a prepare hook. Registration order does not
    /// matter: execution order is (priority, registration ID).
    pub fn register_prepare(&mut self, hook: Arc<dyn PrepareHook>) {
        self.prepare_hooks.push(hook);
        self.prepare_hooks
            .sort_by(|a, b| (a.priority(), a.id()).cmp(&(b.priority(), b.id())));
    }

    /// Registers an outbox hook. Delivery order is (priority,
    /// registration ID).
    pub fn register_outbox(&mut self, hook: Arc<dyn OutboxHook>) {
        self.outbox_hooks.push(hook);
        self.outbox_hooks
            .sort_by(|a, b| (a.priority(), a.id()).cmp(&(b.priority(), b.id())));
    }

    /// Runs one operation through the full lifecycle with an
    /// asynchronous commit step. The commit future is created only
    /// after the fixed gate, prepare hooks, and commit-time
    /// reauthorization have succeeded.
    ///
    /// A failed commit leaves the ledger entry `Admitted`, so a
    /// retry resumes at the recorded prepare cursor and reauthorizes
    /// before creating the next commit future.
    ///
    /// # Errors
    ///
    /// [`LifecycleRejection`] naming the stage that refused:
    /// gate, replay/reentrancy, prepare (veto or contract),
    /// reauthorization, or the commit step itself.
    pub async fn run_async<F>(
        &self,
        operation_id: OperationId,
        envelope: &Envelope,
        context: &AdmissionContext,
        commit: F,
    ) -> Result<PipelineOutcome, LifecycleRejection>
    where
        F: for<'a> FnOnce(
            &'a CommitInput<'a>,
        ) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>>,
    {
        {
            let mut in_flight = self
                .in_flight
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if !in_flight.insert(operation_id.clone()) {
                return Err(LifecycleRejection::ReentrantOperation { operation_id });
            }
        }
        let _guard = InFlightGuard {
            set: &self.in_flight,
            operation_id: operation_id.clone(),
        };

        // Stage 1 — the fixed gate. Nothing below runs for an
        // envelope the gate refused.
        let receipt = self
            .gate
            .admit(envelope, context)
            .map_err(LifecycleRejection::Gate)?;
        let claims = AdmissionClaims::default();

        // Stage 2 — replay / idempotency against the ledger.
        let mut entry = match self.ledger.entry(&operation_id) {
            Some(entry) => {
                if entry.envelope_id != *receipt.envelope_id() {
                    return Err(LifecycleRejection::Replay {
                        operation_id,
                        problem: "operation ID is already bound to a different envelope".to_owned(),
                    });
                }
                match entry.state {
                    OpState::Committed => {
                        return Ok(PipelineOutcome::AlreadyCommitted {
                            receipt: entry.receipt,
                        });
                    }
                    OpState::Admitted => entry,
                    OpState::Rejected => LedgerEntry {
                        envelope_id: receipt.envelope_id().clone(),
                        receipt: receipt.clone(),
                        annotations: Vec::new(),
                        prepare_cursor: 0,
                        follow_ups: Vec::new(),
                        state: OpState::Admitted,
                    },
                }
            }
            None => LedgerEntry {
                envelope_id: receipt.envelope_id().clone(),
                receipt: receipt.clone(),
                annotations: Vec::new(),
                prepare_cursor: 0,
                follow_ups: Vec::new(),
                state: OpState::Admitted,
            },
        };
        self.ledger.record(operation_id.clone(), entry.clone());

        // Stage 3 — prepare hooks, in deterministic order,
        // resuming at the recorded cursor.
        let follow_ups = FollowUpSink::from_queued(entry.follow_ups.clone());
        while entry.prepare_cursor < self.prepare_hooks.len() {
            let hook = &self.prepare_hooks[entry.prepare_cursor];
            let input = PrepareInput {
                operation_id: &operation_id,
                receipt: &receipt,
                envelope,
                context,
                claims: &claims,
                annotations: &entry.annotations,
                follow_ups: &follow_ups,
            };
            match hook.prepare(&input) {
                PrepareDecision::Proceed => {}
                PrepareDecision::Annotate(annotations) => {
                    self.check_annotations(hook, &annotations, entry.annotations.len())?;
                    entry.annotations.extend(annotations);
                }
                PrepareDecision::Veto { reason } => {
                    entry.state = OpState::Rejected;
                    self.ledger.record(operation_id.clone(), entry);
                    return Err(LifecycleRejection::Vetoed {
                        hook: hook.id().clone(),
                        reason,
                    });
                }
            }
            entry.prepare_cursor += 1;
            entry.follow_ups = follow_ups.snapshot();
            self.ledger.record(operation_id.clone(), entry.clone());
        }

        // Stage 4 — commit-time reauthorization against current
        // policy, immediately before the async commit is created.
        if let Err(rejection) = self.reauthorizer.reauthorize(&receipt, context) {
            entry.state = OpState::Rejected;
            self.ledger.record(operation_id.clone(), entry);
            return Err(LifecycleRejection::Reauthorization(rejection));
        }
        let policy_epoch = self.reauthorizer.policy_epoch();

        // Stage 5 — await the caller's state transition. A failure
        // keeps the entry Admitted: outcome unknown and resumable.
        let commit_input = CommitInput {
            operation_id: &operation_id,
            receipt: &receipt,
            context,
            claims: &claims,
            annotations: &entry.annotations,
        };
        if let Err(problem) = commit(&commit_input).await {
            return Err(LifecycleRejection::CommitFailed { problem });
        }
        entry.state = OpState::Committed;
        self.ledger.record(operation_id.clone(), entry.clone());

        // Stage 6 — outbox delivery, at least once; delivery failure
        // is recorded pending and never undoes the commit.
        let mut pending_outbox = Vec::new();
        for hook in &self.outbox_hooks {
            let event = OutboxEvent {
                event_id: event_id_for(receipt.envelope_id(), hook.id()),
                operation_id: operation_id.clone(),
                envelope_id: receipt.envelope_id().clone(),
                receipt: receipt.clone(),
                annotations: entry.annotations.clone(),
            };
            if let Err(reason) = hook.deliver(&event) {
                self.journal.record_pending(PendingDelivery {
                    event_id: event.event_id.clone(),
                    hook_id: hook.id().clone(),
                    event,
                    last_error: reason,
                    attempts: 1,
                });
                pending_outbox.push(hook.id().clone());
            }
        }

        Ok(PipelineOutcome::Committed {
            receipt,
            annotations: entry.annotations,
            pending_outbox,
            follow_ups: follow_ups.drain(),
            policy_epoch,
        })
    }

    /// Runs one operation through the full lifecycle.
    ///
    /// `commit` is the caller's state transition; it runs exactly
    /// once per successful pass, after reauthorization, and only
    /// for an operation the ledger has not already committed.
    ///
    /// # Errors
    ///
    /// [`LifecycleRejection`] naming the stage that refused:
    /// gate, replay/reentrancy, prepare (veto or contract),
    /// reauthorization, or the commit step itself.
    pub fn run(
        &self,
        operation_id: OperationId,
        envelope: &Envelope,
        context: &AdmissionContext,
        commit: impl FnOnce(&CommitInput<'_>) -> Result<(), String>,
    ) -> Result<PipelineOutcome, LifecycleRejection> {
        self.run_with_gate(
            operation_id,
            envelope,
            context,
            AdmissionClaims::default(),
            |gate, envelope, context| gate.admit(envelope, context),
            |_, _, _| Ok(()),
            commit,
        )
    }

    /// Runs a transport-verified carrier through the same replay,
    /// ordered hooks, commit-time authorization, commit and outbox
    /// stages as [`Self::run`]. The caller first verifies its sealed
    /// transport proof, then supplies a canonical carrier descriptor;
    /// the gate checks its payload, scope and domain while skipping only
    /// the descriptor envelope's own signature verification.
    ///
    /// This is for trusted transport adapters such as Bridge. It must
    /// never be called directly from an untrusted route with caller
    /// supplied identity fields.
    pub fn run_transport_verified(
        &self,
        operation_id: OperationId,
        envelope: &Envelope,
        context: &AdmissionContext,
        claims: AdmissionClaims,
        reauthorize_claims: impl FnOnce(
            &AdmissionReceipt,
            &AdmissionContext,
            &AdmissionClaims,
        ) -> Result<(), AdmissionRejection>,
        commit: impl FnOnce(&CommitInput<'_>) -> Result<(), String>,
    ) -> Result<PipelineOutcome, LifecycleRejection> {
        let gate = &self.gate;
        self.run_with_gate(
            operation_id,
            envelope,
            context,
            claims,
            |gate, envelope, context| gate.admit_transport_verified(envelope, context),
            move |receipt, context, claims| {
                let current = gate.admit_transport_verified(envelope, context)?;
                if current.envelope_id() != receipt.envelope_id() {
                    return Err(AdmissionRejection::Policy {
                        problem: "the Bridge carrier identity changed before commit".to_owned(),
                    });
                }
                reauthorize_claims(receipt, context, claims)
            },
            commit,
        )
    }

    fn run_with_gate(
        &self,
        operation_id: OperationId,
        envelope: &Envelope,
        context: &AdmissionContext,
        claims: AdmissionClaims,
        admit: impl FnOnce(
            &AdmissionGate,
            &Envelope,
            &AdmissionContext,
        ) -> Result<AdmissionReceipt, AdmissionRejection>,
        reauthorize_claims: impl FnOnce(
            &AdmissionReceipt,
            &AdmissionContext,
            &AdmissionClaims,
        ) -> Result<(), AdmissionRejection>,
        commit: impl FnOnce(&CommitInput<'_>) -> Result<(), String>,
    ) -> Result<PipelineOutcome, LifecycleRejection> {
        {
            let mut in_flight = self
                .in_flight
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if !in_flight.insert(operation_id.clone()) {
                return Err(LifecycleRejection::ReentrantOperation { operation_id });
            }
        }
        let _guard = InFlightGuard {
            set: &self.in_flight,
            operation_id: operation_id.clone(),
        };

        // Stage 1 — the fixed gate. Nothing below runs for an
        // envelope the gate refused.
        let receipt = admit(&self.gate, envelope, context).map_err(LifecycleRejection::Gate)?;

        // Stage 2 — replay / idempotency against the ledger.
        let mut entry = match self.ledger.entry(&operation_id) {
            Some(entry) => {
                if entry.envelope_id != *receipt.envelope_id() {
                    return Err(LifecycleRejection::Replay {
                        operation_id,
                        problem: "operation ID is already bound to a different envelope".to_owned(),
                    });
                }
                match entry.state {
                    OpState::Committed => {
                        return Ok(PipelineOutcome::AlreadyCommitted {
                            receipt: entry.receipt,
                        });
                    }
                    OpState::Admitted => entry,
                    OpState::Rejected => LedgerEntry {
                        envelope_id: receipt.envelope_id().clone(),
                        receipt: receipt.clone(),
                        annotations: Vec::new(),
                        follow_ups: Vec::new(),
                        prepare_cursor: 0,
                        follow_ups: Vec::new(),
                        state: OpState::Admitted,
                    },
                }
            }
            None => LedgerEntry {
                envelope_id: receipt.envelope_id().clone(),
                receipt: receipt.clone(),
                annotations: Vec::new(),
                follow_ups: Vec::new(),
                prepare_cursor: 0,
                follow_ups: Vec::new(),
                state: OpState::Admitted,
            },
        };
        self.ledger.record(operation_id.clone(), entry.clone());

        // Stage 3 — prepare hooks, in deterministic order,
        // resuming at the recorded cursor. Persist requests alongside
        // the cursor so a commit retry can deliver them without rerunning hooks.
        let follow_ups = FollowUpSink::from_queued(entry.follow_ups.clone());
        while entry.prepare_cursor < self.prepare_hooks.len() {
            let hook = &self.prepare_hooks[entry.prepare_cursor];
            let input = PrepareInput {
                operation_id: &operation_id,
                receipt: &receipt,
                envelope,
                context,
                claims: &claims,
                annotations: &entry.annotations,
                follow_ups: &follow_ups,
            };
            match hook.prepare(&input) {
                PrepareDecision::Proceed => {}
                PrepareDecision::Annotate(annotations) => {
                    self.check_annotations(hook, &annotations, entry.annotations.len())?;
                    entry.annotations.extend(annotations);
                }
                PrepareDecision::Veto { reason } => {
                    entry.state = OpState::Rejected;
                    self.ledger.record(operation_id.clone(), entry);
                    return Err(LifecycleRejection::Vetoed {
                        hook: hook.id().clone(),
                        reason,
                    });
                }
            }
            entry.follow_ups.extend(follow_ups.drain());
            entry.prepare_cursor += 1;
            entry.follow_ups = follow_ups.snapshot();
            self.ledger.record(operation_id.clone(), entry.clone());
        }

        // Stage 4 — commit-time reauthorization against current
        // policy. Revocation during the prepare phase lands here.
        if let Err(rejection) = self.reauthorizer.reauthorize(&receipt, context) {
            entry.state = OpState::Rejected;
            self.ledger.record(operation_id.clone(), entry);
            return Err(LifecycleRejection::Reauthorization(rejection));
        }
        if let Err(rejection) = reauthorize_claims(&receipt, context, &claims) {
            entry.state = OpState::Rejected;
            self.ledger.record(operation_id.clone(), entry);
            return Err(LifecycleRejection::Reauthorization(rejection));
        }
        let policy_epoch = self.reauthorizer.policy_epoch();

        // Stage 5 — the caller's commit step. A failure leaves
        // the entry Admitted: outcome unknown, resumable, never
        // reported as rolled back.
        let commit_input = CommitInput {
            operation_id: &operation_id,
            receipt: &receipt,
            context,
            claims: &claims,
            annotations: &entry.annotations,
        };
        if let Err(problem) = commit(&commit_input) {
            return Err(LifecycleRejection::CommitFailed { problem });
        }
        entry.state = OpState::Committed;
        self.ledger.record(operation_id.clone(), entry.clone());

        // Stage 6 — outbox delivery, at least once, failures
        // recorded pending. The commit stands regardless.
        let mut pending_outbox = Vec::new();
        for hook in &self.outbox_hooks {
            let event = OutboxEvent {
                event_id: event_id_for(receipt.envelope_id(), hook.id()),
                operation_id: operation_id.clone(),
                envelope_id: receipt.envelope_id().clone(),
                receipt: receipt.clone(),
                annotations: entry.annotations.clone(),
            };
            if let Err(reason) = hook.deliver(&event) {
                self.journal.record_pending(PendingDelivery {
                    event_id: event.event_id.clone(),
                    hook_id: hook.id().clone(),
                    event,
                    last_error: reason,
                    attempts: 1,
                });
                pending_outbox.push(hook.id().clone());
            }
        }

        Ok(PipelineOutcome::Committed {
            receipt,
            annotations: entry.annotations,
            pending_outbox,
            follow_ups: entry.follow_ups,
            policy_epoch,
        })
    }

    fn check_annotations(
        &self,
        hook: &Arc<dyn PrepareHook>,
        annotations: &[Annotation],
        already: usize,
    ) -> Result<(), LifecycleRejection> {
        let contract = |problem: String| LifecycleRejection::HookContract {
            hook: hook.id().clone(),
            problem,
        };
        if annotations.len() > MAX_ANNOTATIONS_PER_HOOK {
            return Err(contract(format!(
                "returned {} annotations, over the per-hook budget of {MAX_ANNOTATIONS_PER_HOOK}",
                annotations.len()
            )));
        }
        let bytes: usize = annotations.iter().map(|a| a.value.len()).sum();
        if bytes > MAX_ANNOTATION_BYTES_PER_HOOK {
            return Err(contract(format!(
                "returned {bytes} annotation value bytes, over the per-hook budget of {MAX_ANNOTATION_BYTES_PER_HOOK}"
            )));
        }
        if already + annotations.len() > MAX_ANNOTATIONS_TOTAL {
            return Err(contract(format!(
                "operation would exceed the total annotation budget of {MAX_ANNOTATIONS_TOTAL}"
            )));
        }
        for annotation in annotations {
            if annotation.namespace() != hook.namespace() {
                return Err(contract(format!(
                    "annotation namespace {:?} is not the hook's registered namespace {:?}",
                    annotation.namespace(),
                    hook.namespace()
                )));
            }
        }
        Ok(())
    }

    /// Retries every pending outbox delivery by stable event ID.
    /// Returns the hook IDs whose deliveries are still pending
    /// afterwards. Committed state is never touched here.
    ///
    /// # Errors
    ///
    /// [`LifecycleRejection::OutboxUnavailable`] when the
    /// journal's records cannot be trusted (issue #20568):
    /// the retry attempts no delivery and does not modify the
    /// journal, so a corrupt durable record is preserved for
    /// operator repair instead of panicking the process.
    pub fn retry_outbox(&self) -> Result<Vec<HookId>, LifecycleRejection> {
        let mut still_pending = Vec::new();
        let pending = self
            .journal
            .pending()
            .map_err(|problem| LifecycleRejection::OutboxUnavailable { problem })?;
        for pending in pending {
            let Some(hook) = self
                .outbox_hooks
                .iter()
                .find(|hook| hook.id() == &pending.hook_id)
            else {
                still_pending.push(pending.hook_id.clone());
                continue;
            };
            match hook.deliver(&pending.event) {
                Ok(()) => self.journal.clear(&pending.event_id, &pending.hook_id),
                Err(reason) => {
                    self.journal.record_pending(PendingDelivery {
                        attempts: pending.attempts + 1,
                        last_error: reason,
                        ..pending.clone()
                    });
                    still_pending.push(pending.hook_id.clone());
                }
            }
        }
        Ok(still_pending)
    }
}

// ---------------------------------------------------------------------------
// Durable policy-epoch source (issue #17179, slice 1)
// ---------------------------------------------------------------------------

/// The value [`DurableEpochReauthorizer::policy_epoch`] reports
/// when the durable epoch record cannot be read. The
/// [`Reauthorizer::policy_epoch`] accessor is infallible and
/// audit-only: the pipeline reads it only *after*
/// [`Reauthorizer::reauthorize`] has succeeded, and reauthorization
/// refuses whenever the epoch source is unreadable — so this
/// sentinel can never be recorded as the epoch of a committed
/// outcome. It exists so a broken epoch store is visible in any
/// direct call instead of silently reporting a plausible epoch.
pub const POLICY_EPOCH_UNREADABLE: u64 = u64::MAX;

/// Why a durable policy-epoch read or advance failed. Every
/// variant is fail-closed: a caller judging admission against the
/// epoch must refuse, never fall back to a guessed epoch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PolicyEpochError {
    /// No epoch record exists yet. Policy that has never been
    /// stamped is not policy a commit may rely on.
    Missing,
    /// The epoch record exists but is not one canonical decimal
    /// `u64` (empty, non-numeric, negative, or overflowing).
    Corrupt {
        /// What was wrong with the record.
        problem: String,
    },
    /// An advance tried to move the epoch backwards or sideways.
    /// Epochs are monotone: a policy revision, once current, is
    /// never un-currented by replaying an older stamp.
    Regression {
        /// The epoch currently recorded.
        current: u64,
        /// The epoch the caller tried to move to.
        attempted: u64,
    },
    /// The record could not be read or written at the OS level.
    Io {
        /// The OS error, rendered for the operator.
        problem: String,
    },
}

impl fmt::Display for PolicyEpochError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing => write!(f, "no policy epoch record exists"),
            Self::Corrupt { problem } => write!(f, "policy epoch record is corrupt: {problem}"),
            Self::Regression { current, attempted } => {
                write!(
                    f,
                    "policy epoch regression refused: current {current}, attempted {attempted}"
                )
            }
            Self::Io { problem } => write!(f, "policy epoch record I/O failed: {problem}"),
        }
    }
}

impl std::error::Error for PolicyEpochError {}

/// A durable source of the current policy epoch (issue #17179):
/// the production counterpart of the fixed epochs test
/// reauthorizers hard-code. Commit-time reauthorization reads the
/// epoch through this seam, so a policy revision — a revocation —
/// stamped by another process or a previous run is what the next
/// commit is judged against, across process restarts.
pub trait PolicyEpochSource: Send + Sync {
    /// The currently recorded epoch.
    ///
    /// # Errors
    ///
    /// [`PolicyEpochError`] when no trustworthy epoch exists
    /// (missing, corrupt, or unreadable). Callers must treat every
    /// error as fail-closed.
    fn current_epoch(&self) -> Result<u64, PolicyEpochError>;

    /// Records `epoch` as the current epoch and returns it. The
    /// advance is monotone: it refuses any value at or below the
    /// recorded epoch, and it never overwrites a corrupt record
    /// (a corrupt record is an operator incident, not a stamp to
    /// paper over).
    ///
    /// # Errors
    ///
    /// [`PolicyEpochError::Regression`] for a non-advancing value,
    /// or the read/write failure that made the advance unsafe.
    fn advance_to(&self, epoch: u64) -> Result<u64, PolicyEpochError>;
}

/// A [`PolicyEpochSource`] backed by one small file holding the
/// epoch as canonical decimal text. Writes are atomic (a sibling
/// temporary file, fsynced and renamed over the record), so a
/// crash mid-advance leaves either the old epoch or the new one —
/// never a torn record — and a reader in another process sees the
/// same. This is the durable adapter behind the admission gate's
/// commit-time reauthorization (issue #17179, slice 1); the ledger
/// adapter is slice 2 and the outbox journal adapter is slice 3.
#[derive(Debug)]
pub struct FilePolicyEpochSource {
    path: PathBuf,
    advance_lock: Mutex<()>,
}

static EPOCH_TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

impl FilePolicyEpochSource {
    /// A source over the epoch record at `path`. The record is
    /// neither created nor read until first use: a missing record
    /// is the fail-closed [`PolicyEpochError::Missing`], not an
    /// implicit epoch 0.
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            advance_lock: Mutex::new(()),
        }
    }

    /// The path of the epoch record.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    fn read_epoch(&self) -> Result<u64, PolicyEpochError> {
        let content = match fs::read_to_string(&self.path) {
            Ok(content) => content,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Err(PolicyEpochError::Missing);
            }
            Err(error) => {
                return Err(PolicyEpochError::Io {
                    problem: error.to_string(),
                });
            }
        };
        parse_epoch_record(&content)
    }

    fn write_epoch(&self, epoch: u64) -> Result<(), PolicyEpochError> {
        let io_error = |error: std::io::Error| PolicyEpochError::Io {
            problem: error.to_string(),
        };
        let counter = EPOCH_TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let tmp_path = self
            .path
            .with_extension(format!("tmp-{}-{counter}", std::process::id()));
        let write_result = (|| {
            let mut tmp = fs::File::create(&tmp_path).map_err(io_error)?;
            std::io::Write::write_all(&mut tmp, format!("{epoch}\n").as_bytes())
                .map_err(io_error)?;
            tmp.sync_all().map_err(io_error)?;
            drop(tmp);
            fs::rename(&tmp_path, &self.path).map_err(io_error)?;
            // Best-effort directory fsync so the rename itself is
            // durable; some filesystems refuse it, and the record
            // fsync above already ordered the contents.
            if let Some(parent) = self.path.parent() {
                if let Ok(dir) = fs::File::open(parent) {
                    let _ = dir.sync_all();
                }
            }
            Ok(())
        })();
        if write_result.is_err() {
            let _ = fs::remove_file(&tmp_path);
        }
        write_result
    }
}

/// Parses one epoch record: canonical decimal `u64` text with at
/// most one trailing newline. Anything else is
/// [`PolicyEpochError::Corrupt`] — never a best-effort number.
fn parse_epoch_record(content: &str) -> Result<u64, PolicyEpochError> {
    let corrupt = |problem: &str| PolicyEpochError::Corrupt {
        problem: problem.to_owned(),
    };
    let digits = content.strip_suffix('\n').unwrap_or(content);
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(corrupt("record is not canonical decimal u64 text"));
    }
    digits
        .parse::<u64>()
        .map_err(|_| corrupt("record overflows u64"))
}

impl PolicyEpochSource for FilePolicyEpochSource {
    fn current_epoch(&self) -> Result<u64, PolicyEpochError> {
        self.read_epoch()
    }

    fn advance_to(&self, epoch: u64) -> Result<u64, PolicyEpochError> {
        let _guard = self
            .advance_lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match self.read_epoch() {
            Ok(current) if epoch <= current => {
                return Err(PolicyEpochError::Regression {
                    current,
                    attempted: epoch,
                });
            }
            Ok(_) | Err(PolicyEpochError::Missing) => {}
            Err(error) => return Err(error),
        }
        self.write_epoch(epoch)?;
        // Read back what the rename landed: the advance reports
        // success only for the epoch a fresh reader would see.
        match self.read_epoch() {
            Ok(read_back) if read_back == epoch => Ok(epoch),
            Ok(read_back) => Err(PolicyEpochError::Io {
                problem: format!("epoch read-back mismatch: wrote {epoch}, read {read_back}"),
            }),
            Err(error) => Err(error),
        }
    }
}

/// A [`Reauthorizer`] that binds commit-time reauthorization to a
/// durable [`PolicyEpochSource`] (issue #17179, slice 1). The
/// inner reauthorizer still renders the policy judgment; this
/// wrapper guarantees the judgment is made against policy state
/// that survives restarts:
///
/// - [`Self::reauthorize`] reads the durable epoch first. A
///   missing, corrupt, or unreadable record refuses the commit
///   with [`AdmissionRejection::Policy`] — fail-closed, exactly as
///   the issue's oracle requires ("commit-time reauthorization
///   reads it, fail-closed on absence/corruption").
/// - [`Self::policy_epoch`] reports the durable epoch, or
///   [`POLICY_EPOCH_UNREADABLE`] when it cannot be read (see that
///   constant for why the sentinel can never reach a committed
///   outcome).
pub struct DurableEpochReauthorizer<S, R> {
    source: S,
    inner: R,
}

impl<S, R> DurableEpochReauthorizer<S, R> {
    /// Wraps `inner` so its judgments are gated on the durable
    /// epoch held by `source`.
    pub fn new(source: S, inner: R) -> Self {
        Self { source, inner }
    }

    /// The durable epoch source.
    #[must_use]
    pub fn source(&self) -> &S {
        &self.source
    }

    /// The reauthorizer rendering the policy judgment.
    #[must_use]
    pub fn inner(&self) -> &R {
        &self.inner
    }
}

impl<S, R> Reauthorizer for DurableEpochReauthorizer<S, R>
where
    S: PolicyEpochSource,
    R: Reauthorizer,
{
    fn policy_epoch(&self) -> u64 {
        self.source
            .current_epoch()
            .unwrap_or(POLICY_EPOCH_UNREADABLE)
    }

    fn reauthorize(
        &self,
        receipt: &AdmissionReceipt,
        context: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        self.source
            .current_epoch()
            .map_err(|error| AdmissionRejection::Policy {
                problem: format!(
                    "durable policy epoch unavailable ({error}); refusing commit fail-closed"
                ),
            })?;
        self.inner.reauthorize(receipt, context)
    }
}

// ---------------------------------------------------------------------------
// Durable operation ledger (issue #17179, slice 2)
// ---------------------------------------------------------------------------

/// Fail-closed halt for the durable ledger. The
/// [`OperationLedger`] trait has no error channel — `entry`
/// returns an `Option`, `record` returns nothing — so a ledger
/// whose durable record cannot be trusted has exactly one safe
/// behaviour left: stop the process rather than improvise state.
/// Returning `None` for a committed operation would let a replay
/// re-run its commit step (the double-apply the #10192 oracle
/// forbids), and appending to a corrupt log would bury the
/// incident under new records. A corrupt or unreadable ledger
/// file is an operator incident: restore or repair the record,
/// then restart.
#[allow(clippy::panic)]
fn ledger_fail_closed(problem: String) -> ! {
    panic!("durable admission ledger (issue #17179) is unusable: {problem}")
}

fn ledger_hex_encode(bytes: &[u8]) -> String {
    let mut hex = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        hex.push_str(&format!("{byte:02x}"));
    }
    hex
}

fn ledger_hex_decode(text: &str) -> Option<Vec<u8>> {
    if text.len() % 2 != 0 || !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok())
        .collect()
}

fn ledger_content_id_text(id: &ContentId) -> String {
    format!(
        "{}:{}",
        id.profile().token(),
        ledger_hex_encode(id.digest())
    )
}

fn ledger_parse_content_id(text: &str) -> Result<ContentId, String> {
    let (token, digest_hex) = text
        .split_once(':')
        .ok_or_else(|| format!("content ID {text:?} has no profile separator"))?;
    let profile = HashProfile::from_token(token)
        .ok_or_else(|| format!("content ID profile {token:?} is not an admitted profile"))?;
    let digest = ledger_hex_decode(digest_hex)
        .ok_or_else(|| format!("content ID digest {digest_hex:?} is not hex"))?;
    let digest: [u8; 32] = digest
        .try_into()
        .map_err(|_| "content ID digest is not 32 bytes".to_owned())?;
    Ok(ContentId::new(profile, digest))
}

fn ledger_state_text(state: OpState) -> &'static str {
    match state {
        OpState::Admitted => "admitted",
        OpState::Committed => "committed",
        OpState::Rejected => "rejected",
    }
}

fn ledger_parse_state(text: &str) -> Result<OpState, String> {
    match text {
        "admitted" => Ok(OpState::Admitted),
        "committed" => Ok(OpState::Committed),
        "rejected" => Ok(OpState::Rejected),
        other => Err(format!("unknown operation state {other:?}")),
    }
}

/// Encodes one ledger entry as one record line. The format is
/// `adm-ledger-v1` followed by space-separated `key=value`
/// tokens; every free-form string and byte string is hex, so no
/// value can break the line structure. Follow-up envelopes ride
/// as their canonical bytes — the same bytes their envelope ID
/// hashes — so a decoded follow-up is the identical signed
/// object, never a reconstruction.
fn ledger_encode_record(operation_id: &OperationId, entry: &LedgerEntry) -> String {
    let receipt = &entry.receipt;
    let mut line = String::from("adm-ledger-v1");
    line.push_str(&format!(
        " op={}",
        ledger_hex_encode(operation_id.as_str().as_bytes())
    ));
    line.push_str(&format!(" state={}", ledger_state_text(entry.state)));
    line.push_str(&format!(" cursor={}", entry.prepare_cursor));
    line.push_str(&format!(
        " env={}",
        ledger_content_id_text(entry.envelope_id.content_id())
    ));
    line.push_str(&format!(
        " pay={}",
        ledger_content_id_text(receipt.payload_id().content_id())
    ));
    line.push_str(&format!(
        " signer={}",
        ledger_hex_encode(receipt.signer_id().as_bytes())
    ));
    line.push_str(&format!(
        " tenant={}",
        ledger_hex_encode(receipt.tenant_scope().as_bytes())
    ));
    line.push_str(&format!(" plen={}", receipt.payload_length()));
    line.push_str(&format!(" ann={}", entry.annotations.len()));
    for annotation in &entry.annotations {
        line.push_str(&format!(
            " ans={}",
            ledger_hex_encode(annotation.namespace().as_bytes())
        ));
        line.push_str(&format!(
            " akey={}",
            ledger_hex_encode(annotation.key().as_bytes())
        ));
        line.push_str(&format!(" aval={}", ledger_hex_encode(annotation.value())));
    }
    line.push_str(&format!(" fu={}", entry.follow_ups.len()));
    for follow_up in &entry.follow_ups {
        let canonical = follow_up
            .envelope
            .canonical_bytes()
            .unwrap_or_else(|error| {
                ledger_fail_closed(format!(
                    "follow-up envelope for operation {} does not encode: {error:?}",
                    follow_up.operation_id
                ))
            });
        line.push_str(&format!(
            " fop={}",
            ledger_hex_encode(follow_up.operation_id.as_str().as_bytes())
        ));
        line.push_str(&format!(" fenv={}", ledger_hex_encode(&canonical)));
    }
    line
}

fn ledger_next<'a>(tokens: &[&'a str], pos: &mut usize, key: &str) -> Result<&'a str, String> {
    let token = tokens
        .get(*pos)
        .ok_or_else(|| format!("record ends before the {key} token"))?;
    *pos += 1;
    let prefix = format!("{key}=");
    token
        .strip_prefix(prefix.as_str())
        .ok_or_else(|| format!("expected a {key}= token, found {token:?}"))
}

fn ledger_text_field(tokens: &[&str], pos: &mut usize, key: &str) -> Result<String, String> {
    let hex = ledger_next(tokens, pos, key)?;
    let bytes = ledger_hex_decode(hex).ok_or_else(|| format!("{key} value {hex:?} is not hex"))?;
    String::from_utf8(bytes).map_err(|_| format!("{key} value is not UTF-8"))
}

fn ledger_parse_record(line: &str) -> Result<(OperationId, LedgerEntry), String> {
    let tokens: Vec<&str> = line.split(' ').collect();
    if tokens.first() != Some(&"adm-ledger-v1") {
        return Err(format!(
            "record does not start with adm-ledger-v1: {line:?}"
        ));
    }
    let mut pos = 1;
    let operation_id = OperationId::new(ledger_text_field(&tokens, &mut pos, "op")?)
        .map_err(|error| format!("recorded operation ID is invalid: {error}"))?;
    let state = ledger_parse_state(ledger_next(&tokens, &mut pos, "state")?)?;
    let cursor: usize = ledger_next(&tokens, &mut pos, "cursor")?
        .parse()
        .map_err(|_| "recorded prepare cursor is not a number".to_owned())?;
    let envelope_id = EnvelopeId::from_content_id(ledger_parse_content_id(ledger_next(
        &tokens, &mut pos, "env",
    )?)?);
    let payload_id = PayloadId::from_content_id(ledger_parse_content_id(ledger_next(
        &tokens, &mut pos, "pay",
    )?)?);
    let signer_id = ledger_text_field(&tokens, &mut pos, "signer")?;
    let tenant_scope = ledger_text_field(&tokens, &mut pos, "tenant")?;
    let payload_length: u64 = ledger_next(&tokens, &mut pos, "plen")?
        .parse()
        .map_err(|_| "recorded payload length is not a number".to_owned())?;
    let receipt = AdmissionReceipt::from_recorded(
        envelope_id.clone(),
        payload_id,
        signer_id,
        tenant_scope,
        payload_length,
    );
    let annotation_count: usize = ledger_next(&tokens, &mut pos, "ann")?
        .parse()
        .map_err(|_| "recorded annotation count is not a number".to_owned())?;
    let mut annotations = Vec::with_capacity(annotation_count);
    for _ in 0..annotation_count {
        let namespace = ledger_text_field(&tokens, &mut pos, "ans")?;
        let key = ledger_text_field(&tokens, &mut pos, "akey")?;
        let value_hex = ledger_next(&tokens, &mut pos, "aval")?;
        let value = ledger_hex_decode(value_hex)
            .ok_or_else(|| format!("annotation value {value_hex:?} is not hex"))?;
        annotations.push(
            Annotation::new(namespace, key, value)
                .map_err(|error| format!("recorded annotation is invalid: {error}"))?,
        );
    }
    let follow_up_count: usize = ledger_next(&tokens, &mut pos, "fu")?
        .parse()
        .map_err(|_| "recorded follow-up count is not a number".to_owned())?;
    let mut follow_ups = Vec::with_capacity(follow_up_count);
    for _ in 0..follow_up_count {
        let follow_up_id = OperationId::new(ledger_text_field(&tokens, &mut pos, "fop")?)
            .map_err(|error| format!("recorded follow-up ID is invalid: {error}"))?;
        let envelope_hex = ledger_next(&tokens, &mut pos, "fenv")?;
        let envelope_bytes = ledger_hex_decode(envelope_hex)
            .ok_or_else(|| format!("follow-up envelope {envelope_hex:?} is not hex"))?;
        let envelope = Envelope::decode(&envelope_bytes)
            .map_err(|error| format!("recorded follow-up envelope does not decode: {error}"))?;
        follow_ups.push(QueuedOperation {
            operation_id: follow_up_id,
            envelope,
        });
    }
    if pos != tokens.len() {
        return Err(format!(
            "record has {} unexpected trailing tokens",
            tokens.len() - pos
        ));
    }
    Ok((
        operation_id,
        LedgerEntry {
            envelope_id,
            receipt,
            annotations,
            prepare_cursor: cursor,
            follow_ups,
            state,
        },
    ))
}

/// A durable [`OperationLedger`] backed by one append-only log
/// file (issue #17179, slice 2): the production counterpart of
/// [`MemoryOperationLedger`], and the ledger half of this issue
/// (the policy-epoch source is slice 1; the outbox journal
/// adapter is slice 3).
///
/// Every [`OperationLedger::record`] appends one full entry
/// snapshot as a single line and fsyncs before returning, so a
/// record the pipeline acted on is a record a restarted process
/// reads back. [`OperationLedger::entry`] folds the log
/// last-record-wins per operation. Records are never edited or
/// deleted — a state transition is a new line, exactly the
/// append-only shape the issue names — so the log is also the
/// audit trail of admission decisions: which envelope each
/// operation bound, what the gate receipt recorded, how far
/// prepare progressed, and where the operation rests.
///
/// Fail-closed, per the parent oracle: a missing file is an
/// empty ledger (nothing was ever recorded), but a file that
/// exists and cannot be read or parsed in full halts the process
/// via [`ledger_fail_closed`] rather than guessing at state —
/// see that function for why the trait leaves no safer option.
///
/// One ledger object serializes its own reads and writes; the
/// format assumes a single writing process at a time (the same
/// assumption slice 1's epoch advance lock makes), with readers
/// in other processes seeing every fsynced record.
///
/// The fold is kept in memory between calls (#15142). Each call
/// reads only the bytes appended since the last one, so a call
/// costs the new records, not the whole log: before this, every
/// `entry` and `record` re-parsed every line, and a node that had
/// admitted `n` events paid for all `n` on each new one. A log
/// that got shorter was replaced, so it is folded again from the
/// start.
#[derive(Debug)]
pub struct FileOperationLedger {
    path: PathBuf,
    access_lock: Mutex<LedgerFold>,
}

/// The ledger log as far as it has been read: the
/// last-record-wins fold of every complete line before `offset`.
#[derive(Debug, Default)]
struct LedgerFold {
    /// Bytes of the log folded so far; always just after a newline.
    offset: u64,
    /// Complete lines folded so far, for the line number in a
    /// fail-closed report.
    lines: usize,
    entries: BTreeMap<OperationId, LedgerEntry>,
}

impl FileOperationLedger {
    /// A ledger over the log at `path`. The file is neither
    /// created nor read until first use: a missing file is the
    /// empty ledger, not an implicit state.
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            access_lock: Mutex::new(LedgerFold::default()),
        }
    }

    /// The path of the ledger log.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Brings `fold` up to date with the log. Only the bytes past
    /// `fold.offset` are read. A trailing line with no newline yet
    /// is returned rather than folded, so it is read again once it
    /// is complete; as the last line, it wins over the fold.
    fn load(&self, fold: &mut LedgerFold) -> Option<(OperationId, LedgerEntry)> {
        let mut file = match fs::File::open(&self.path) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                *fold = LedgerFold::default();
                return None;
            }
            Err(error) => self.read_failed(&error),
        };
        let length = match file.metadata() {
            Ok(metadata) => metadata.len(),
            Err(error) => self.read_failed(&error),
        };
        if length < fold.offset {
            *fold = LedgerFold::default();
        }
        let mut appended = Vec::new();
        let read = std::io::Seek::seek(&mut file, std::io::SeekFrom::Start(fold.offset))
            .and_then(|_| std::io::Read::read_to_end(&mut file, &mut appended));
        if let Err(error) = read {
            self.read_failed(&error);
        }
        let appended = match String::from_utf8(appended) {
            Ok(text) => text,
            Err(error) => self.read_failed(&error),
        };
        let complete = appended.rfind('\n').map_or(0, |end| end + 1);
        let (lines, partial) = appended.split_at(complete);
        for line in lines.lines() {
            fold.lines += 1;
            let index = fold.lines;
            let (operation_id, entry) = self.parse_line(line, index);
            fold.entries.insert(operation_id, entry);
        }
        fold.offset += complete as u64;
        (!partial.is_empty()).then(|| self.parse_line(partial, fold.lines + 1))
    }

    fn parse_line(&self, line: &str, number: usize) -> (OperationId, LedgerEntry) {
        match ledger_parse_record(line) {
            Ok(record) => record,
            Err(problem) => ledger_fail_closed(format!(
                "ledger record at {} line {number} is corrupt: {problem}",
                self.path.display()
            )),
        }
    }

    fn read_failed(&self, error: &dyn fmt::Display) -> ! {
        ledger_fail_closed(format!(
            "cannot read ledger record at {}: {error}",
            self.path.display()
        ))
    }
}

impl OperationLedger for FileOperationLedger {
    fn entry(&self, operation_id: &OperationId) -> Option<LedgerEntry> {
        let mut fold = self
            .access_lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let found = match self.load(&mut fold) {
            Some((partial_id, partial)) if &partial_id == operation_id => Some(partial),
            _ => fold.entries.get(operation_id).cloned(),
        };
        drop(fold);
        found
    }

    fn record(&self, operation_id: OperationId, entry: LedgerEntry) {
        let mut fold = self
            .access_lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        // Never append to a log that does not parse in full: the
        // fold must stay trustworthy for every later reader.
        let _ = self.load(&mut fold);
        let mut line = ledger_encode_record(&operation_id, &entry);
        line.push('\n');
        let appended = (|| -> Result<(), std::io::Error> {
            let mut file = fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&self.path)?;
            std::io::Write::write_all(&mut file, line.as_bytes())?;
            file.sync_all()
        })();
        if let Err(error) = appended {
            ledger_fail_closed(format!(
                "cannot append ledger record at {}: {error}",
                self.path.display()
            ));
        }
        // Held to here on purpose: the append is serialized with
        // this ledger's other reads and writes.
        drop(fold);
    }
}

// ---------------------------------------------------------------------------
// Durable outbox journal (issue #17179, slice 3)
// ---------------------------------------------------------------------------

/// Halts on a durable outbox record that cannot be trusted on
/// a WRITE path, mirroring [`ledger_fail_closed`]: appending to
/// or clearing from a journal that does not parse in full would
/// guess at delivery state — dropping a pending record silently
/// breaks at-least-once delivery (a committed side-effect would
/// never be retried), and inventing one risks duplicate delivery
/// the receiver did not dedupe against a real stable ID. An
/// operator repairs or removes the record and restarts. The
/// READ path does not halt (issue #20568):
/// [`OutboxJournal::pending`] returns the problem as an error
/// and [`AdmissionPipeline::retry_outbox`] surfaces it as
/// [`LifecycleRejection::OutboxUnavailable`], leaving the
/// corrupt bytes untouched.
#[allow(clippy::panic)]
fn outbox_fail_closed(problem: String) -> ! {
    panic!("durable admission outbox (issue #17179) is unusable: {problem}")
}

fn outbox_encode_pending(pending: &PendingDelivery) -> String {
    let receipt = &pending.event.receipt;
    let mut line = String::from("adm-outbox-v1 kind=pending");
    line.push_str(&format!(
        " evid={}",
        ledger_hex_encode(pending.event_id.as_bytes())
    ));
    line.push_str(&format!(
        " hook={}",
        ledger_hex_encode(pending.hook_id.as_str().as_bytes())
    ));
    line.push_str(&format!(
        " op={}",
        ledger_hex_encode(pending.event.operation_id.as_str().as_bytes())
    ));
    line.push_str(&format!(
        " env={}",
        ledger_content_id_text(pending.event.envelope_id.content_id())
    ));
    line.push_str(&format!(
        " pay={}",
        ledger_content_id_text(receipt.payload_id().content_id())
    ));
    line.push_str(&format!(
        " signer={}",
        ledger_hex_encode(receipt.signer_id().as_bytes())
    ));
    line.push_str(&format!(
        " tenant={}",
        ledger_hex_encode(receipt.tenant_scope().as_bytes())
    ));
    line.push_str(&format!(" plen={}", receipt.payload_length()));
    line.push_str(&format!(" attempts={}", pending.attempts));
    line.push_str(&format!(
        " err={}",
        ledger_hex_encode(pending.last_error.as_bytes())
    ));
    line.push_str(&format!(" ann={}", pending.event.annotations.len()));
    for annotation in &pending.event.annotations {
        line.push_str(&format!(
            " ans={}",
            ledger_hex_encode(annotation.namespace().as_bytes())
        ));
        line.push_str(&format!(
            " akey={}",
            ledger_hex_encode(annotation.key().as_bytes())
        ));
        line.push_str(&format!(" aval={}", ledger_hex_encode(annotation.value())));
    }
    line
}

fn outbox_encode_cleared(event_id: &str, hook_id: &HookId) -> String {
    format!(
        "adm-outbox-v1 kind=cleared evid={} hook={}",
        ledger_hex_encode(event_id.as_bytes()),
        ledger_hex_encode(hook_id.as_str().as_bytes())
    )
}

fn outbox_parse_record(
    line: &str,
) -> Result<(bool, (String, HookId), Option<PendingDelivery>), String> {
    let tokens: Vec<&str> = line.split(' ').collect();
    if tokens.first() != Some(&"adm-outbox-v1") {
        return Err(format!(
            "record does not start with adm-outbox-v1: {line:?}"
        ));
    }
    let mut pos = 1;
    let kind = ledger_next(&tokens, &mut pos, "kind")?;
    let event_id = ledger_text_field(&tokens, &mut pos, "evid")?;
    let hook_id = HookId::new(ledger_text_field(&tokens, &mut pos, "hook")?)
        .map_err(|error| format!("recorded hook ID is invalid: {error}"))?;
    let key = (event_id.clone(), hook_id);
    match kind {
        "cleared" => {
            if pos != tokens.len() {
                return Err(format!(
                    "record has {} unexpected trailing tokens",
                    tokens.len() - pos
                ));
            }
            Ok((false, key, None))
        }
        "pending" => {
            let operation_id = OperationId::new(ledger_text_field(&tokens, &mut pos, "op")?)
                .map_err(|error| format!("recorded operation ID is invalid: {error}"))?;
            let envelope_id = EnvelopeId::from_content_id(ledger_parse_content_id(ledger_next(
                &tokens, &mut pos, "env",
            )?)?);
            let payload_id = PayloadId::from_content_id(ledger_parse_content_id(ledger_next(
                &tokens, &mut pos, "pay",
            )?)?);
            let signer_id = ledger_text_field(&tokens, &mut pos, "signer")?;
            let tenant_scope = ledger_text_field(&tokens, &mut pos, "tenant")?;
            let payload_length: u64 = ledger_next(&tokens, &mut pos, "plen")?
                .parse()
                .map_err(|_| "recorded payload length is not a number".to_owned())?;
            let receipt = AdmissionReceipt::from_recorded(
                envelope_id.clone(),
                payload_id,
                signer_id,
                tenant_scope,
                payload_length,
            );
            let attempts: u32 = ledger_next(&tokens, &mut pos, "attempts")?
                .parse()
                .map_err(|_| "recorded attempts count is not a number".to_owned())?;
            let last_error = ledger_text_field(&tokens, &mut pos, "err")?;
            let annotation_count: usize = ledger_next(&tokens, &mut pos, "ann")?
                .parse()
                .map_err(|_| "recorded annotation count is not a number".to_owned())?;
            let mut annotations = Vec::with_capacity(annotation_count);
            for _ in 0..annotation_count {
                let namespace = ledger_text_field(&tokens, &mut pos, "ans")?;
                let key = ledger_text_field(&tokens, &mut pos, "akey")?;
                let value_hex = ledger_next(&tokens, &mut pos, "aval")?;
                let value = ledger_hex_decode(value_hex)
                    .ok_or_else(|| format!("annotation value {value_hex:?} is not hex"))?;
                annotations.push(
                    Annotation::new(namespace, key, value)
                        .map_err(|error| format!("recorded annotation is invalid: {error}"))?,
                );
            }
            if pos != tokens.len() {
                return Err(format!(
                    "record has {} unexpected trailing tokens",
                    tokens.len() - pos
                ));
            }
            let pending = PendingDelivery {
                event_id: event_id.clone(),
                hook_id: key.1.clone(),
                event: OutboxEvent {
                    event_id,
                    operation_id,
                    envelope_id,
                    receipt,
                    annotations,
                },
                last_error,
                attempts,
            };
            Ok((true, key, Some(pending)))
        }
        other => Err(format!("unknown outbox record kind {other:?}")),
    }
}

/// A durable [`OutboxJournal`] backed by one append-only log
/// file (issue #17179, slice 3): the production counterpart of
/// [`MemoryOutboxJournal`], completing this issue's adapter set
/// (the policy-epoch source is slice 1; the operation ledger is
/// slice 2).
///
/// Every mutation appends one line and fsyncs before returning:
/// [`OutboxJournal::record_pending`] appends a full pending
/// snapshot, [`OutboxJournal::clear`] appends a tombstone.
/// [`OutboxJournal::pending`] folds the log in order —
/// last-record-wins per (event ID, hook ID), tombstones remove —
/// so a delivery that failed before a restart is still pending
/// after it (at-least-once survives the process), a retry's
/// updated attempt count replaces the earlier snapshot instead
/// of duplicating the delivery (dedupe on replay, by the same
/// stable ID the receiver dedupes on), and a cleared delivery
/// never resurrects. Records are never edited or deleted, so
/// the log is also the audit trail of delivery attempts.
///
/// Fail-closed, per the parent oracle: a missing file is an
/// empty journal (nothing was ever recorded pending), but a
/// file that exists and cannot be read or parsed in full is
/// never guessed at — reads surface the problem as an error
/// (issue #20568) and writes halt the process via
/// [`outbox_fail_closed`] rather than building on records
/// that do not parse.
///
/// One journal object serializes its own reads and writes; the
/// format assumes a single writing process at a time (the same
/// assumption the ledger adapter makes), with readers in other
/// processes seeing every fsynced record.
#[derive(Debug)]
pub struct FileOutboxJournal {
    path: PathBuf,
    access_lock: Mutex<()>,
}

impl FileOutboxJournal {
    /// A journal over the log at `path`. The file is neither
    /// created nor read until first use: a missing file is the
    /// empty journal, not an implicit state.
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            access_lock: Mutex::new(()),
        }
    }

    /// The path of the outbox log.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    fn load(&self) -> Result<BTreeMap<(String, HookId), PendingDelivery>, String> {
        let content = match fs::read_to_string(&self.path) {
            Ok(content) => content,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(BTreeMap::new());
            }
            Err(error) => {
                return Err(format!(
                    "cannot read outbox record at {}: {error}",
                    self.path.display()
                ));
            }
        };
        let mut pending = BTreeMap::new();
        for (index, line) in content.lines().enumerate() {
            match outbox_parse_record(line) {
                Ok((true, key, Some(delivery))) => {
                    pending.insert(key, delivery);
                }
                Ok((false, key, None)) => {
                    pending.remove(&key);
                }
                Ok(_) => {
                    return Err(format!(
                        "outbox record at {} line {} is inconsistent",
                        self.path.display(),
                        index + 1
                    ));
                }
                Err(problem) => {
                    return Err(format!(
                        "outbox record at {} line {} is corrupt: {problem}",
                        self.path.display(),
                        index + 1
                    ));
                }
            }
        }
        Ok(pending)
    }

    /// The fold for a write path: a journal that does not parse
    /// in full halts via [`outbox_fail_closed`], exactly as
    /// before the read path gained its error channel.
    fn load_for_write(&self) -> BTreeMap<(String, HookId), PendingDelivery> {
        self.load()
            .unwrap_or_else(|problem| outbox_fail_closed(problem))
    }

    fn append(&self, line: &str) {
        // Never append to a log that does not parse in full: the
        // fold must stay trustworthy for every later reader.
        let _ = self.load_for_write();
        let mut line = line.to_owned();
        line.push('\n');
        let appended = (|| -> Result<(), std::io::Error> {
            let mut file = fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&self.path)?;
            std::io::Write::write_all(&mut file, line.as_bytes())?;
            file.sync_all()
        })();
        if let Err(error) = appended {
            outbox_fail_closed(format!(
                "cannot append outbox record at {}: {error}",
                self.path.display()
            ));
        }
    }
}

impl OutboxJournal for FileOutboxJournal {
    fn record_pending(&self, pending: PendingDelivery) {
        let _guard = self
            .access_lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        self.append(&outbox_encode_pending(&pending));
    }

    fn pending(&self) -> Result<Vec<PendingDelivery>, String> {
        let _guard = self
            .access_lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        Ok(self.load()?.into_values().collect())
    }

    fn clear(&self, event_id: &str, hook_id: &HookId) {
        let _guard = self
            .access_lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if self
            .load_for_write()
            .contains_key(&(event_id.to_owned(), hook_id.clone()))
        {
            self.append(&outbox_encode_cleared(event_id, hook_id));
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;
    use ed25519_dalek::SigningKey;
    use id_core::admission_gate::{GatePolicy, ScopeBindingAuthorizer, StaticSignerDirectory};
    use id_core::id_shape::HashProfile;
    use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
    use std::sync::OnceLock;

    const RAW: HashProfile = HashProfile::RawBlake3_256;
    const DOMAIN: &str = "id/atlas";
    const TENANT: &str = "tenant-a";

    fn signing_key(seed: u8) -> SigningKey {
        SigningKey::from_bytes(&[seed; 32])
    }

    fn envelope(payload: Vec<u8>) -> Envelope {
        let key = signing_key(11);
        let body = Body {
            domain: DOMAIN.to_string(),
            context: TENANT.to_string(),
            subject: None,
            graph: None,
            predecessor: None,
            signer_id: "alice".to_string(),
            key: key.verifying_key().to_bytes(),
            suite: SUITE_ED25519.to_string(),
            payload_id: PayloadId::of(RAW, &payload).unwrap(),
            payload_length: payload.len() as u64,
        };
        Envelope::sign(body, payload, &key).unwrap()
    }

    fn context() -> AdmissionContext {
        AdmissionContext::new("alice", TENANT, "admission:write").unwrap()
    }

    fn gate() -> AdmissionGate {
        let mut directory = StaticSignerDirectory::new();
        directory.register("alice", signing_key(11).verifying_key().to_bytes());
        AdmissionGate::new(
            GatePolicy::admitting([DOMAIN.to_string()]),
            directory,
            ScopeBindingAuthorizer,
        )
    }

    #[derive(Default)]
    struct StubReauthorizer {
        revoked: Mutex<bool>,
    }

    impl Reauthorizer for StubReauthorizer {
        fn policy_epoch(&self) -> u64 {
            7
        }

        fn reauthorize(
            &self,
            _receipt: &AdmissionReceipt,
            _context: &AdmissionContext,
        ) -> Result<(), AdmissionRejection> {
            if *self.revoked.lock().unwrap() {
                Err(AdmissionRejection::Policy {
                    problem: "signer revoked at current policy epoch".to_string(),
                })
            } else {
                Ok(())
            }
        }
    }

    struct TracingReauthorizer(Arc<Mutex<Vec<&'static str>>>);

    struct RejectFirstReauthorizer {
        calls: Arc<Mutex<usize>>,
        reject_first: Mutex<bool>,
    }

    impl Reauthorizer for RejectFirstReauthorizer {
        fn policy_epoch(&self) -> u64 {
            9
        }

        fn reauthorize(
            &self,
            _receipt: &AdmissionReceipt,
            _context: &AdmissionContext,
        ) -> Result<(), AdmissionRejection> {
            *self.calls.lock().unwrap() += 1;
            let mut reject_first = self.reject_first.lock().unwrap();
            if *reject_first {
                *reject_first = false;
                Err(AdmissionRejection::Policy {
                    problem: "transient reauthorization denial".to_string(),
                })
            } else {
                Ok(())
            }
        }
    }

    impl Reauthorizer for TracingReauthorizer {
        fn policy_epoch(&self) -> u64 {
            9
        }

        fn reauthorize(
            &self,
            _receipt: &AdmissionReceipt,
            _context: &AdmissionContext,
        ) -> Result<(), AdmissionRejection> {
            self.0.lock().unwrap().push("reauthorize");
            Ok(())
        }
    }

    struct FnPrepareHook {
        id: HookId,
        priority: i32,
        namespace: String,
        f: Box<dyn Fn(&PrepareInput<'_>) -> PrepareDecision + Send + Sync>,
    }

    impl PrepareHook for FnPrepareHook {
        fn id(&self) -> &HookId {
            &self.id
        }

        fn namespace(&self) -> &str {
            &self.namespace
        }

        fn priority(&self) -> i32 {
            self.priority
        }

        fn prepare(&self, input: &PrepareInput<'_>) -> PrepareDecision {
            (self.f)(input)
        }
    }

    fn prepare_hook(
        id: &str,
        priority: i32,
        f: impl Fn(&PrepareInput<'_>) -> PrepareDecision + Send + Sync + 'static,
    ) -> Arc<dyn PrepareHook> {
        Arc::new(FnPrepareHook {
            id: HookId::new(id).unwrap(),
            priority,
            namespace: format!("ns/{id}"),
            f: Box::new(f),
        })
    }

    struct FnOutboxHook {
        id: HookId,
        priority: i32,
        f: Mutex<Box<dyn FnMut(&OutboxEvent) -> Result<(), String> + Send>>,
    }

    impl OutboxHook for FnOutboxHook {
        fn id(&self) -> &HookId {
            &self.id
        }

        fn priority(&self) -> i32 {
            self.priority
        }

        fn deliver(&self, event: &OutboxEvent) -> Result<(), String> {
            (self.f.lock().unwrap())(event)
        }
    }

    struct Rig {
        pipeline: AdmissionPipeline,
        reauthorizer: Arc<StubReauthorizer>,
        ledger: Arc<MemoryOperationLedger>,
        journal: Arc<MemoryOutboxJournal>,
    }

    fn rig() -> Rig {
        let reauthorizer = Arc::new(StubReauthorizer::default());
        let ledger = Arc::new(MemoryOperationLedger::new());
        let journal = Arc::new(MemoryOutboxJournal::new());
        let pipeline = AdmissionPipeline::new(
            gate(),
            reauthorizer.clone(),
            ledger.clone(),
            journal.clone(),
        );
        Rig {
            pipeline,
            reauthorizer,
            ledger,
            journal,
        }
    }

    fn op(id: &str) -> OperationId {
        OperationId::new(id).unwrap()
    }

    fn ok_commit(_: &CommitInput<'_>) -> Result<(), String> {
        Ok(())
    }

    #[tokio::test]
    async fn async_commit_follows_reauthorization_and_resumes_after_failure() {
        // Oracle (#21954): a commit-stage failure leaves the operation
        // admitted; retry reauthorizes and commits without rerunning the
        // completed prepare hook (prepare exactly once across both tries).
        let trace = Arc::new(Mutex::new(Vec::new()));
        let ledger = Arc::new(MemoryOperationLedger::new());
        let pipeline = AdmissionPipeline::new(
            gate(),
            Arc::new(TracingReauthorizer(trace.clone())),
            ledger.clone(),
            Arc::new(MemoryOutboxJournal::new()),
        );
        let mut pipeline = pipeline;
        let prepare_trace = trace.clone();
        pipeline.register_prepare(prepare_hook("ordered", 0, move |_| {
            prepare_trace.lock().unwrap().push("prepare");
            PrepareDecision::Proceed
        }));

        let first_trace = trace.clone();
        let error = pipeline
            .run_async(
                op("async-resume"),
                &envelope(vec![9; 8]),
                &context(),
                move |_| {
                    Box::pin(async move {
                        tokio::task::yield_now().await;
                        first_trace.lock().unwrap().push("commit");
                        Err("temporary store failure".to_owned())
                    })
                },
            )
            .await
            .unwrap_err();
        assert_eq!(error.stage(), "commit");
        assert_eq!(
            ledger.entry(&op("async-resume")).unwrap().state,
            OpState::Admitted
        );

        let retry_trace = trace.clone();
        let outcome = pipeline
            .run_async(
                op("async-resume"),
                &envelope(vec![9; 8]),
                &context(),
                move |_| {
                    Box::pin(async move {
                        tokio::task::yield_now().await;
                        retry_trace.lock().unwrap().push("commit");
                        Ok(())
                    })
                },
            )
            .await
            .unwrap();

        assert!(matches!(
            outcome,
            PipelineOutcome::Committed {
                policy_epoch: 9,
                ..
            }
        ));
        assert_eq!(
            ledger.entry(&op("async-resume")).unwrap().state,
            OpState::Committed
        );
        assert_eq!(
            *trace.lock().unwrap(),
            ["prepare", "reauthorize", "commit", "reauthorize", "commit"]
        );
        assert_eq!(
            trace
                .lock()
                .unwrap()
                .iter()
                .filter(|step| **step == "prepare")
                .count(),
            1,
            "a commit retry resumes from the prepare cursor"
        );
    }

    #[test]
    fn reauthorization_denial_retries_fresh_and_reruns_prepare() {
        // Oracle (#21954): a reauthorization refusal at the commit-time
        // check parks the operation `Rejected`; a retry of a rejected
        // operation starts fresh, so prepare runs again (2 total).
        let trace: Arc<Mutex<Vec<&'static str>>> = Arc::new(Mutex::new(Vec::new()));
        let reauth_calls = Arc::new(Mutex::new(0));
        let ledger = Arc::new(MemoryOperationLedger::new());
        let commit_calls = Arc::new(Mutex::new(0));
        let mut pipeline = AdmissionPipeline::new(
            gate(),
            Arc::new(RejectFirstReauthorizer {
                calls: reauth_calls.clone(),
                reject_first: Mutex::new(true),
            }),
            ledger.clone(),
            Arc::new(MemoryOutboxJournal::new()),
        );
        let prepare_trace = trace.clone();
        pipeline.register_prepare(prepare_hook("counter", 0, move |_| {
            prepare_trace.lock().unwrap().push("prepare");
            PrepareDecision::Proceed
        }));

        let env = envelope(vec![12; 8]);
        let first_commits = commit_calls.clone();
        let err = pipeline
            .run(op("op-reauth-retry"), &env, &context(), move |_| {
                *first_commits.lock().unwrap() += 1;
                Ok(())
            })
            .unwrap_err();
        assert_eq!(err.class(), "policy");
        assert_eq!(err.stage(), "reauthorize");
        assert_eq!(
            ledger.entry(&op("op-reauth-retry")).unwrap().state,
            OpState::Rejected
        );
        assert_eq!(*commit_calls.lock().unwrap(), 0, "denial must not commit");

        let retry_commits = commit_calls.clone();
        let outcome = pipeline
            .run(op("op-reauth-retry"), &env, &context(), move |_| {
                *retry_commits.lock().unwrap() += 1;
                Ok(())
            })
            .unwrap();
        assert_eq!(*commit_calls.lock().unwrap(), 1);
        assert!(matches!(outcome, PipelineOutcome::Committed { .. }));
        assert_eq!(
            trace
                .lock()
                .unwrap()
                .iter()
                .filter(|step| **step == "prepare")
                .count(),
            2,
            "a rejected operation retries from a fresh prepare pass"
        );
        assert_eq!(
            *reauth_calls.lock().unwrap(),
            2,
            "both attempts reach the commit-time reauthorization"
        );
    }

    #[test]
    fn prepare_hooks_run_in_priority_then_id_order() {
        let mut rig = rig();
        let trace: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        for (id, priority) in [("zeta", 5), ("alpha", 5), ("mid", 1), ("beta", 5)] {
            let trace = trace.clone();
            rig.pipeline
                .register_prepare(prepare_hook(id, priority, move |_| {
                    trace.lock().unwrap().push(id.to_string());
                    PrepareDecision::Proceed
                }));
        }
        let outcome = rig
            .pipeline
            .run(op("op-order"), &envelope(vec![1; 8]), &context(), ok_commit)
            .unwrap();
        assert!(matches!(outcome, PipelineOutcome::Committed { .. }));
        assert_eq!(
            *trace.lock().unwrap(),
            ["mid", "alpha", "beta", "zeta"],
            "phase order is (priority, registration ID), not registration order"
        );
    }

    #[test]
    fn veto_blocks_commit_and_retry_starts_fresh() {
        let mut rig = self::rig();
        let veto = Arc::new(Mutex::new(true));
        let veto_in_hook = veto.clone();
        rig.pipeline
            .register_prepare(prepare_hook("gatekeeper", 0, move |_| {
                if *veto_in_hook.lock().unwrap() {
                    PrepareDecision::Veto {
                        reason: "not yet".to_string(),
                    }
                } else {
                    PrepareDecision::Proceed
                }
            }));
        let committed = Arc::new(Mutex::new(false));
        let committed_in_commit = committed.clone();
        let commit = move |_: &CommitInput<'_>| {
            *committed_in_commit.lock().unwrap() = true;
            Ok(())
        };
        let err = rig
            .pipeline
            .run(op("op-veto"), &envelope(vec![2; 8]), &context(), commit)
            .unwrap_err();
        assert_eq!(err.class(), "vetoed");
        assert_eq!(err.stage(), "prepare");
        assert!(
            !*committed.lock().unwrap(),
            "a vetoed operation never commits"
        );
        assert_eq!(
            rig.ledger.entry(&op("op-veto")).unwrap().state,
            OpState::Rejected
        );

        *veto.lock().unwrap() = false;
        let outcome = rig
            .pipeline
            .run(op("op-veto"), &envelope(vec![2; 8]), &context(), ok_commit)
            .unwrap();
        assert!(matches!(outcome, PipelineOutcome::Committed { .. }));
    }

    /// Gate fixture for claims-reauthorization tests: a shared switch flips
    /// the outcome, and a shared counter records every invocation so the
    /// retry oracle can assert how often reauthorization ran.
    fn claims_reauth(
        allow: Arc<Mutex<bool>>,
        calls: Arc<Mutex<usize>>,
    ) -> impl FnOnce(
        &AdmissionReceipt,
        &AdmissionContext,
        &AdmissionClaims,
    ) -> Result<(), AdmissionRejection> {
        move |_receipt: &AdmissionReceipt,
              _context: &AdmissionContext,
              _claims: &AdmissionClaims| {
            *calls.lock().unwrap() += 1;
            if *allow.lock().unwrap() {
                Ok(())
            } else {
                Err(AdmissionRejection::Policy {
                    problem: "claims denied at current policy epoch".to_string(),
                })
            }
        }
    }

    #[test]
    fn claims_reauthorization_denial_marks_rejected_and_retry_starts_fresh() {
        let mut rig = self::rig();
        let prepare_runs = Arc::new(Mutex::new(0usize));
        let prepare_runs_in_hook = prepare_runs.clone();
        rig.pipeline
            .register_prepare(prepare_hook("claims-counter", 0, move |_| {
                *prepare_runs_in_hook.lock().unwrap() += 1;
                PrepareDecision::Proceed
            }));

        let allow = Arc::new(Mutex::new(false));
        let reauth_calls = Arc::new(Mutex::new(0usize));
        let env = envelope(vec![8; 8]);

        let err = rig
            .pipeline
            .run_transport_verified(
                op("op-claims"),
                &env,
                &context(),
                AdmissionClaims::default(),
                claims_reauth(allow.clone(), reauth_calls.clone()),
                |_: &CommitInput<'_>| panic!("denied claims must never commit"),
            )
            .unwrap_err();
        assert_eq!(err.class(), "policy");
        assert_eq!(err.stage(), "reauthorize");
        assert_eq!(*reauth_calls.lock().unwrap(), 1);
        assert_eq!(
            rig.ledger.entry(&op("op-claims")).unwrap().state,
            OpState::Rejected,
            "a claims-reauthorization refusal must persist OpState::Rejected"
        );

        // A rejected op retries from the start: the prepare hook runs again,
        // then authorized claims commit. With the old behaviour the cursor
        // stayed at 1 (Admitted) and this retry skipped prepare entirely.
        *allow.lock().unwrap() = true;
        let prepares_before = *prepare_runs.lock().unwrap();
        let outcome = rig
            .pipeline
            .run_transport_verified(
                op("op-claims"),
                &env,
                &context(),
                AdmissionClaims::default(),
                claims_reauth(allow.clone(), reauth_calls.clone()),
                ok_commit,
            )
            .unwrap();
        assert!(matches!(outcome, PipelineOutcome::Committed { .. }));
        assert_eq!(
            *prepare_runs.lock().unwrap() - prepares_before,
            1,
            "a retry after a claims refusal must prepare fresh, not resume at the cursor"
        );
        assert_eq!(*reauth_calls.lock().unwrap(), 2);
    }

    #[test]
    fn revocation_during_prepare_blocks_commit() {
        let mut rig = rig();
        let reauthorizer = rig.reauthorizer.clone();
        rig.pipeline
            .register_prepare(prepare_hook("revoker", 0, move |_| {
                *reauthorizer.revoked.lock().unwrap() = true;
                PrepareDecision::Proceed
            }));
        let committed = Arc::new(Mutex::new(false));
        let committed_in_commit = committed.clone();
        let err = rig
            .pipeline
            .run(
                op("op-revoked"),
                &envelope(vec![3; 8]),
                &context(),
                move |_: &CommitInput<'_>| {
                    *committed_in_commit.lock().unwrap() = true;
                    Ok(())
                },
            )
            .unwrap_err();
        assert_eq!(err.stage(), "reauthorize");
        assert_eq!(err.class(), "policy");
        assert!(!*committed.lock().unwrap());
    }

    #[test]
    fn committed_operation_replay_resolves_already_committed() {
        let rig = rig();
        let env = envelope(vec![4; 8]);
        let first = rig
            .pipeline
            .run(op("op-once"), &env, &context(), ok_commit)
            .unwrap();
        let PipelineOutcome::Committed { receipt, .. } = first else {
            panic!("first run must commit");
        };
        let second = rig
            .pipeline
            .run(op("op-once"), &env, &context(), |_| {
                panic!("an already-committed operation must not re-run the commit step")
            })
            .unwrap();
        let PipelineOutcome::AlreadyCommitted { receipt: original } = second else {
            panic!("second run must resolve as already committed");
        };
        assert_eq!(original, receipt);
    }

    #[test]
    fn operation_id_reuse_with_a_different_envelope_is_a_replay() {
        let rig = rig();
        rig.pipeline
            .run(op("op-bound"), &envelope(vec![5; 8]), &context(), ok_commit)
            .unwrap();
        let err = rig
            .pipeline
            .run(op("op-bound"), &envelope(vec![6; 8]), &context(), ok_commit)
            .unwrap_err();
        assert_eq!(err.class(), "replay");
        assert_eq!(err.stage(), "replay");
    }

    #[test]
    fn reentrant_same_operation_is_rejected() {
        let cell: Arc<OnceLock<Arc<AdmissionPipeline>>> = Arc::new(OnceLock::new());
        let mut rig = rig();
        let cell_in_hook = cell.clone();
        let inner_class: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
        let inner_in_hook = inner_class.clone();
        rig.pipeline
            .register_prepare(prepare_hook("loopy", 0, move |input| {
                let pipeline = cell_in_hook.get().expect("pipeline cell set").clone();
                let inner = pipeline.run(
                    input.operation_id.clone(),
                    input.envelope,
                    input.context,
                    ok_commit,
                );
                *inner_in_hook.lock().unwrap() = Some(match inner {
                    Ok(_) => "ok".to_string(),
                    Err(rejection) => rejection.class().to_string(),
                });
                PrepareDecision::Proceed
            }));
        let pipeline = Arc::new(rig.pipeline);
        assert!(cell.set(pipeline.clone()).is_ok());
        let outcome = pipeline
            .run(op("op-loop"), &envelope(vec![7; 8]), &context(), ok_commit)
            .unwrap();
        assert!(matches!(outcome, PipelineOutcome::Committed { .. }));
        assert_eq!(inner_class.lock().unwrap().as_deref(), Some("reentrant"));
    }

    #[test]
    fn annotation_namespace_and_budget_are_enforced() {
        let mut rig = rig();
        rig.pipeline
            .register_prepare(prepare_hook("foreign", 0, |_| {
                PrepareDecision::Annotate(vec![Annotation::new("ns/other", "k", vec![1]).unwrap()])
            }));
        let err = rig
            .pipeline
            .run(
                op("op-foreign"),
                &envelope(vec![8; 8]),
                &context(),
                ok_commit,
            )
            .unwrap_err();
        assert_eq!(err.class(), "hook_contract");

        let mut rig = self::rig();
        rig.pipeline
            .register_prepare(prepare_hook("chatty", 0, |input| {
                let annotations = (0..=MAX_ANNOTATIONS_PER_HOOK)
                    .map(|i| Annotation::new("ns/chatty", format!("k{i}"), vec![1]).unwrap())
                    .collect();
                let _ = input;
                PrepareDecision::Annotate(annotations)
            }));
        let err = rig
            .pipeline
            .run(
                op("op-chatty"),
                &envelope(vec![9; 8]),
                &context(),
                ok_commit,
            )
            .unwrap_err();
        assert_eq!(err.class(), "hook_contract");
    }

    #[test]
    fn commit_failure_leaves_the_operation_resumable() {
        let mut rig = rig();
        let prepare_runs = Arc::new(Mutex::new(0_u32));
        let runs_in_hook = prepare_runs.clone();
        rig.pipeline
            .register_prepare(prepare_hook("counter", 0, move |_| {
                *runs_in_hook.lock().unwrap() += 1;
                PrepareDecision::Proceed
            }));
        let env = envelope(vec![10; 8]);
        let err = rig
            .pipeline
            .run(op("op-flaky"), &env, &context(), |_| {
                Err("store unavailable".to_string())
            })
            .unwrap_err();
        assert_eq!(err.class(), "commit_failed");
        assert_eq!(
            rig.ledger.entry(&op("op-flaky")).unwrap().state,
            OpState::Admitted,
            "an unknown commit outcome stays resumable, never rejected or rolled back"
        );

        let outcome = rig
            .pipeline
            .run(op("op-flaky"), &env, &context(), ok_commit)
            .unwrap();
        assert!(matches!(outcome, PipelineOutcome::Committed { .. }));
        assert_eq!(
            *prepare_runs.lock().unwrap(),
            1,
            "a resumed operation continues the prepare trace at its cursor"
        );
    }

    #[test]
    fn follow_up_survives_repeated_commit_failures_until_parent_commits() {
        let mut rig = rig();
        let prepare_runs = Arc::new(Mutex::new(0_u32));
        let runs_in_hook = prepare_runs.clone();
        let child = envelope(vec![42; 8]);
        let child_in_hook = child.clone();
        rig.pipeline
            .register_prepare(prepare_hook("spawner", 0, move |input| {
                *runs_in_hook.lock().unwrap() += 1;
                input
                    .follow_ups
                    .request(op("op-child-resumable"), child_in_hook.clone());
                PrepareDecision::Proceed
            }));

        let parent = envelope(vec![13; 8]);
        let attempts = Arc::new(Mutex::new(0_u32));
        for _ in 0..2 {
            let attempts_in_commit = attempts.clone();
            let err = rig
                .pipeline
                .run(op("op-parent-resumable"), &parent, &context(), move |_| {
                    *attempts_in_commit.lock().unwrap() += 1;
                    Err("store unavailable".to_string())
                })
                .unwrap_err();
            assert_eq!(err.class(), "commit_failed");
        }

        let outcome = rig
            .pipeline
            .run(
                op("op-parent-resumable"),
                &parent,
                &context(),
                |_: &CommitInput<'_>| {
                    *attempts.lock().unwrap() += 1;
                    Ok(())
                },
            )
            .unwrap();
        let PipelineOutcome::Committed { follow_ups, .. } = outcome else {
            panic!("the successful retry commits the parent");
        };

        assert_eq!(
            *prepare_runs.lock().unwrap(),
            1,
            "retry skips completed hooks"
        );
        assert_eq!(follow_ups.len(), 1, "the request is returned exactly once");
        assert_eq!(follow_ups[0].operation_id, op("op-child-resumable"));
        assert_eq!(
            follow_ups[0].envelope, child,
            "return the original child envelope"
        );
        assert!(
            rig.ledger.entry(&op("op-child-resumable")).is_none(),
            "a follow-up is returned to the caller and never executed inline"
        );
    }

    #[test]
    fn outbox_failure_is_pending_and_retries_by_stable_event_id() {
        let mut rig = rig();
        let attempts: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let attempts_in_hook = attempts.clone();
        rig.pipeline.register_outbox(Arc::new(FnOutboxHook {
            id: HookId::new("mailer").unwrap(),
            priority: 0,
            f: Mutex::new(Box::new(move |event: &OutboxEvent| {
                let mut attempts = attempts_in_hook.lock().unwrap();
                attempts.push(event.event_id.clone());
                if attempts.len() < 2 {
                    Err("smtp down".to_string())
                } else {
                    Ok(())
                }
            })),
        }));
        let outcome = rig
            .pipeline
            .run(op("op-mail"), &envelope(vec![11; 8]), &context(), ok_commit)
            .unwrap();
        let PipelineOutcome::Committed { pending_outbox, .. } = outcome else {
            panic!("the commit stands even when delivery fails");
        };
        assert_eq!(pending_outbox, [HookId::new("mailer").unwrap()]);
        assert_eq!(rig.journal.pending().unwrap().len(), 1);
        assert_eq!(rig.journal.pending().unwrap()[0].attempts, 1);

        let still = rig.pipeline.retry_outbox().unwrap();
        assert_eq!(still, [] as [HookId; 0]);
        assert!(rig.journal.pending().unwrap().is_empty());
        let attempts = attempts.lock().unwrap();
        assert_eq!(attempts.len(), 2);
        assert_eq!(
            attempts[0], attempts[1],
            "redelivery uses the stable event ID"
        );
        assert!(attempts[0].ends_with(":mailer"));
    }

    #[test]
    fn follow_up_requests_are_returned_not_executed() {
        let mut rig = rig();
        rig.pipeline
            .register_prepare(prepare_hook("spawner", 0, |input| {
                input.follow_ups.request(
                    OperationId::new("op-child").unwrap(),
                    input.envelope.clone(),
                );
                PrepareDecision::Proceed
            }));
        let outcome = rig
            .pipeline
            .run(
                op("op-parent"),
                &envelope(vec![12; 8]),
                &context(),
                ok_commit,
            )
            .unwrap();
        let PipelineOutcome::Committed { follow_ups, .. } = outcome else {
            panic!("parent commits");
        };
        assert_eq!(follow_ups.len(), 1);
        assert_eq!(follow_ups[0].operation_id, op("op-child"));
        assert!(
            rig.ledger.entry(&op("op-child")).is_none(),
            "a follow-up is a request for a new run, never an inline execution"
        );
    }
}

#[cfg(test)]
mod epoch_tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;
    use ed25519_dalek::SigningKey;
    use id_core::admission_gate::{GatePolicy, ScopeBindingAuthorizer, StaticSignerDirectory};
    use id_core::id_shape::HashProfile;
    use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};

    const RAW: HashProfile = HashProfile::RawBlake3_256;

    fn temp_epoch_path(tag: &str) -> PathBuf {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "id-admission-epoch-{}-{tag}-{n}",
            std::process::id()
        ))
    }

    fn receipt_and_context() -> (AdmissionReceipt, AdmissionContext) {
        let key = SigningKey::from_bytes(&[11u8; 32]);
        let payload = vec![1u8; 8];
        let body = Body {
            domain: "id/atlas".to_string(),
            context: "tenant-a".to_string(),
            subject: None,
            graph: None,
            predecessor: None,
            signer_id: "alice".to_string(),
            key: key.verifying_key().to_bytes(),
            suite: SUITE_ED25519.to_string(),
            payload_id: PayloadId::of(RAW, &payload).unwrap(),
            payload_length: payload.len() as u64,
        };
        let envelope = Envelope::sign(body, payload, &key).unwrap();
        let context = AdmissionContext::new("alice", "tenant-a", "admission:write").unwrap();
        let mut directory = StaticSignerDirectory::new();
        directory.register("alice", key.verifying_key().to_bytes());
        let gate = AdmissionGate::new(
            GatePolicy::admitting(["id/atlas".to_string()]),
            directory,
            ScopeBindingAuthorizer,
        );
        (gate.admit(&envelope, &context).unwrap(), context)
    }

    struct AlwaysOk;

    impl Reauthorizer for AlwaysOk {
        fn policy_epoch(&self) -> u64 {
            0
        }

        fn reauthorize(
            &self,
            _receipt: &AdmissionReceipt,
            _context: &AdmissionContext,
        ) -> Result<(), AdmissionRejection> {
            Ok(())
        }
    }

    #[test]
    fn missing_record_is_fail_closed() {
        let path = temp_epoch_path("missing");
        let source = FilePolicyEpochSource::new(&path);
        assert_eq!(source.current_epoch(), Err(PolicyEpochError::Missing));

        let (receipt, context) = receipt_and_context();
        let reauthorizer =
            DurableEpochReauthorizer::new(FilePolicyEpochSource::new(&path), AlwaysOk);
        assert_eq!(reauthorizer.policy_epoch(), POLICY_EPOCH_UNREADABLE);
        match reauthorizer.reauthorize(&receipt, &context) {
            Err(AdmissionRejection::Policy { problem }) => {
                assert!(problem.contains("fail-closed"), "{problem}");
            }
            other => panic!("expected fail-closed Policy rejection, got {other:?}"),
        }
    }

    #[test]
    fn advance_survives_reopen_and_is_monotone() {
        let path = temp_epoch_path("monotone");
        {
            let source = FilePolicyEpochSource::new(&path);
            assert_eq!(source.advance_to(7), Ok(7));
            assert_eq!(source.current_epoch(), Ok(7));
            assert_eq!(
                source.advance_to(7),
                Err(PolicyEpochError::Regression {
                    current: 7,
                    attempted: 7
                })
            );
            assert_eq!(
                source.advance_to(3),
                Err(PolicyEpochError::Regression {
                    current: 7,
                    attempted: 3
                })
            );
        }
        // A fresh source over the same record — the restart case —
        // sees the stamped epoch, not a default.
        let reopened = FilePolicyEpochSource::new(&path);
        assert_eq!(reopened.current_epoch(), Ok(7));
        assert_eq!(reopened.advance_to(8), Ok(8));
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn corrupt_record_is_refused_and_never_clobbered() {
        let path = temp_epoch_path("corrupt");
        fs::write(&path, "not-an-epoch\n").unwrap();
        let source = FilePolicyEpochSource::new(&path);
        assert!(matches!(
            source.current_epoch(),
            Err(PolicyEpochError::Corrupt { .. })
        ));
        assert!(matches!(
            source.advance_to(9),
            Err(PolicyEpochError::Corrupt { .. })
        ));
        assert_eq!(fs::read_to_string(&path).unwrap(), "not-an-epoch\n");

        fs::write(&path, "99999999999999999999999999999\n").unwrap();
        assert!(matches!(
            source.current_epoch(),
            Err(PolicyEpochError::Corrupt { .. })
        ));
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn wrapper_delegates_when_epoch_is_readable() {
        let path = temp_epoch_path("delegate");
        let source = FilePolicyEpochSource::new(&path);
        assert_eq!(source.advance_to(7), Ok(7));
        let reauthorizer = DurableEpochReauthorizer::new(source, AlwaysOk);
        let (receipt, context) = receipt_and_context();
        assert_eq!(reauthorizer.policy_epoch(), 7);
        assert!(reauthorizer.reauthorize(&receipt, &context).is_ok());
        let _ = fs::remove_file(&path);
    }
}

#[cfg(test)]
mod ledger_tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;
    use ed25519_dalek::SigningKey;
    use id_core::admission_gate::{GatePolicy, ScopeBindingAuthorizer, StaticSignerDirectory};
    use id_core::id_shape::HashProfile;
    use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};

    const RAW: HashProfile = HashProfile::RawBlake3_256;

    fn temp_ledger_path(tag: &str) -> PathBuf {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "id-admission-ledger-{}-{tag}-{n}",
            std::process::id()
        ))
    }

    fn admitted() -> (AdmissionReceipt, Envelope) {
        let key = SigningKey::from_bytes(&[11u8; 32]);
        let payload = vec![1u8; 8];
        let body = Body {
            domain: "id/atlas".to_string(),
            context: "tenant-a".to_string(),
            subject: None,
            graph: None,
            predecessor: None,
            signer_id: "alice".to_string(),
            key: key.verifying_key().to_bytes(),
            suite: SUITE_ED25519.to_string(),
            payload_id: PayloadId::of(RAW, &payload).unwrap(),
            payload_length: payload.len() as u64,
        };
        let envelope = Envelope::sign(body, payload, &key).unwrap();
        let context = AdmissionContext::new("alice", "tenant-a", "admission:write").unwrap();
        let mut directory = StaticSignerDirectory::new();
        directory.register("alice", key.verifying_key().to_bytes());
        let gate = AdmissionGate::new(
            GatePolicy::admitting(["id/atlas".to_string()]),
            directory,
            ScopeBindingAuthorizer,
        );
        (gate.admit(&envelope, &context).unwrap(), envelope)
    }

    fn sample_entry(receipt: &AdmissionReceipt, envelope: &Envelope) -> LedgerEntry {
        LedgerEntry {
            envelope_id: receipt.envelope_id().clone(),
            receipt: receipt.clone(),
            annotations: vec![Annotation::new("notes", "k", vec![1, 2, 3]).unwrap()],
            prepare_cursor: 1,
            follow_ups: vec![QueuedOperation {
                operation_id: OperationId::new("op-child").unwrap(),
                envelope: envelope.clone(),
            }],
            state: OpState::Admitted,
        }
    }

    #[test]
    fn round_trip_preserves_the_entry_across_reopen() {
        let path = temp_ledger_path("round-trip");
        let (receipt, envelope) = admitted();
        let entry = sample_entry(&receipt, &envelope);
        let ledger = FileOperationLedger::new(&path);
        ledger.record(OperationId::new("op-1").unwrap(), entry);
        drop(ledger);

        // A fresh ledger over the same log — the restart case —
        // returns the identical entry, receipt included.
        let reopened = FileOperationLedger::new(&path);
        let loaded = reopened
            .entry(&OperationId::new("op-1").unwrap())
            .expect("recorded entry survives reopen");
        assert_eq!(loaded.envelope_id, receipt.envelope_id().clone());
        assert_eq!(loaded.receipt, receipt);
        assert_eq!(loaded.annotations.len(), 1);
        assert_eq!(loaded.annotations[0].namespace(), "notes");
        assert_eq!(loaded.annotations[0].key(), "k");
        assert_eq!(loaded.annotations[0].value(), &[1, 2, 3]);
        assert_eq!(loaded.prepare_cursor, 1);
        assert_eq!(loaded.follow_ups.len(), 1);
        assert_eq!(
            loaded.follow_ups[0].operation_id,
            OperationId::new("op-child").unwrap()
        );
        assert_eq!(loaded.follow_ups[0].envelope, envelope);
        assert_eq!(loaded.state, OpState::Admitted);
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn missing_file_is_an_empty_ledger() {
        let path = temp_ledger_path("missing");
        let ledger = FileOperationLedger::new(&path);
        assert!(
            ledger
                .entry(&OperationId::new("op-none").unwrap())
                .is_none()
        );
    }

    #[test]
    fn last_record_wins_for_state_transitions() {
        let path = temp_ledger_path("transitions");
        let (receipt, envelope) = admitted();
        let mut entry = sample_entry(&receipt, &envelope);
        let ledger = FileOperationLedger::new(&path);
        let operation_id = OperationId::new("op-1").unwrap();
        ledger.record(operation_id.clone(), entry.clone());
        entry.state = OpState::Committed;
        ledger.record(operation_id.clone(), entry);
        let loaded = ledger.entry(&operation_id).expect("entry recorded");
        assert_eq!(loaded.state, OpState::Committed);
        // The append-only log kept both snapshots.
        let content = fs::read_to_string(&path).unwrap();
        assert_eq!(content.lines().count(), 2);
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn a_second_handle_reads_records_appended_after_its_first_read() {
        let path = temp_ledger_path("appended");
        let (receipt, envelope) = admitted();
        let mut entry = sample_entry(&receipt, &envelope);
        let writer = FileOperationLedger::new(&path);
        let reader = FileOperationLedger::new(&path);
        let first = OperationId::new("op-1").unwrap();
        let second = OperationId::new("op-2").unwrap();
        writer.record(first.clone(), entry.clone());
        assert_eq!(reader.entry(&first).unwrap().state, OpState::Admitted);
        assert!(reader.entry(&second).is_none());
        entry.state = OpState::Committed;
        writer.record(first.clone(), entry.clone());
        writer.record(second.clone(), entry);
        // The reader folds only the two new lines, and they win.
        assert_eq!(reader.entry(&first).unwrap().state, OpState::Committed);
        assert_eq!(reader.entry(&second).unwrap().state, OpState::Committed);
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn a_shorter_log_is_folded_again_from_the_start() {
        let path = temp_ledger_path("replaced");
        let (receipt, envelope) = admitted();
        let entry = sample_entry(&receipt, &envelope);
        let ledger = FileOperationLedger::new(&path);
        let first = OperationId::new("op-1").unwrap();
        let second = OperationId::new("op-2").unwrap();
        ledger.record(first.clone(), entry.clone());
        ledger.record(second.clone(), entry);
        assert!(ledger.entry(&second).is_some());
        let content = fs::read_to_string(&path).unwrap();
        let first_line = content.lines().next().unwrap();
        fs::write(&path, format!("{first_line}\n")).unwrap();
        assert!(ledger.entry(&first).is_some());
        assert!(ledger.entry(&second).is_none());
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn a_last_record_without_its_newline_is_read_and_read_again() {
        let path = temp_ledger_path("partial");
        let (receipt, envelope) = admitted();
        let mut entry = sample_entry(&receipt, &envelope);
        let operation_id = OperationId::new("op-1").unwrap();
        let admitted_line = ledger_encode_record(&operation_id, &entry);
        entry.state = OpState::Committed;
        let committed_line = ledger_encode_record(&operation_id, &entry);
        fs::write(&path, format!("{admitted_line}\n{committed_line}")).unwrap();
        let ledger = FileOperationLedger::new(&path);
        assert_eq!(
            ledger.entry(&operation_id).unwrap().state,
            OpState::Committed
        );
        // The unterminated line was not folded, so completing it and
        // appending after it reads it once more, in order.
        entry.state = OpState::Admitted;
        let later_line = ledger_encode_record(&operation_id, &entry);
        let mut file = fs::OpenOptions::new().append(true).open(&path).unwrap();
        std::io::Write::write_all(&mut file, format!("\n{later_line}\n").as_bytes()).unwrap();
        assert_eq!(
            ledger.entry(&operation_id).unwrap().state,
            OpState::Admitted
        );
        let _ = fs::remove_file(&path);
    }

    #[test]
    #[should_panic(expected = "durable admission ledger")]
    fn corrupt_record_fails_closed() {
        let path = temp_ledger_path("corrupt");
        fs::write(&path, "adm-ledger-v1 op=zz state=admitted\n").unwrap();
        let ledger = FileOperationLedger::new(&path);
        let _ = ledger.entry(&OperationId::new("op-1").unwrap());
    }
}

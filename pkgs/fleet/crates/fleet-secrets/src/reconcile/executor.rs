//! Resumable executor and per-item checkpoints (REC-07a, step 9 of
//! the fleet-reconciliation plan for #9159).
//!
//! The executor runs one reconciliation run over a declared scope:
//! it applies each item's approved effect through the step-8
//! [`Applier`], commits a [`VerifiedItemBase`] checkpoint for every
//! item whose effect was read back, queues the checkpoint event for
//! the metadata outbox, and advances the separate
//! [`ScopeWatermark`] only when the whole declared scope resolved.
//! It is the piece that makes restart safe:
//!
//! - **Run gate (T01/T28/T29, FI07).** Before any provider call the
//!   run must hold the exclusive [`ScopeLease`] for its scope, carry
//!   a [`VerifiedBackupProof`] for the same scope and epoch (an
//!   injected typed proof here; reconstructing a backup is step 10),
//!   and make `run_created` durable. Any failure blocks the run with
//!   zero provider calls. Holding the lease never authorizes taking
//!   over an unknown operation: those stay with the step-4 ledger
//!   and are reconciled by lookup, never retried blind.
//! - **Per-item commit (T18/T19, P07).** An item is committed iff
//!   its effect is verified (the `readback_verified` event is
//!   durable before the ledger says verified) and the checkpoint port
//!   accepted the base. Only then is `item_checkpointed` journaled.
//!   A hold, conflict, refusal, unverified acceptance or checkpoint
//!   failure keeps the old base.
//! - **Restart replays no verified effect (FI17, P05).** A committed
//!   item is skipped on every later run with no provider call at all;
//!   an item whose effect landed but was not committed resumes from
//!   the step-4 ledger (`AlreadyEffective`, or reconcile by lookup)
//!   and is never written twice.
//! - **Outbox lag (T20, FI16, P08).** Delivering checkpoint events
//!   to the metadata outbox is independent of the provider. An
//!   outbox outage leaves the events pending locally; the item stays
//!   committed, and [`drain_outbox`] delivers them later with no
//!   provider handle at all, so outbox lag can never re-apply an item.
//! - **Scope watermark (T21/T30, P09).** Item progress never moves
//!   the watermark. It advances, and `run_completed` is journaled,
//!   only when the inventory declared the scope complete and every
//!   item in it is committed.
//!
//! Effects are per item and per provider: there is no
//! cross-provider transaction and none is claimed. No scheduler, no
//! CLI, no live entrypoint. Synthetic fixtures only.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

use sha2::{Digest, Sha256};

use crate::provider::NativeUpdatePort;
use crate::reconcile::apply::{
    Applier, ApplyOutcome, ApplyState, CounterpartCreatePort, CreateInput, ItemReadPort,
    RetireInput, UpdateInput,
};
use crate::reconcile::contract::{
    CheckpointPort, EncryptedArtifactRef, EventKind, EventMeta, EventRecord, JournalPort,
    LogicalId, MappingVersion, NativeBinding, OutboxPort, Plan, PolicyVersion, PortError,
    ReadbackProof, ScopeEpoch, ScopeId, ScopeWatermark, VerifiedItemBase, synthetic_plan_digest,
};

/// The plan step that owns this module.
pub const OWNING_STEP: u32 = 9;

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest.iter() {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

/// The digest a readback proof carries for a field catalog: SHA-256
/// over the sorted catalog in a closed canonical form.
pub fn field_catalog_digest(catalog: &[String]) -> String {
    let mut fields: Vec<&str> = catalog.iter().map(String::as_str).collect();
    fields.sort_unstable();
    fields.dedup();
    let mut canonical = String::from("fleet-recon-catalog/1\n");
    for f in fields {
        canonical.push_str("field:");
        canonical.push_str(f);
        canonical.push('\n');
    }
    sha256_hex(canonical.as_bytes())
}

// ---------------------------------------------------------------
// Run gate
// ---------------------------------------------------------------

/// Exclusive ownership of one scope for one run. Granted outside
/// this module; the executor only checks that the run holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScopeLease {
    pub scope_id: ScopeId,
    pub holder_run_id: String,
}

/// A typed proof that a verified initial backup exists for the
/// scope and epoch. Step 9 takes it as an injected verified fixture;
/// producing one from a real backup is step 10.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedBackupProof {
    pub scope_id: ScopeId,
    pub scope_epoch: ScopeEpoch,
    pub manifest: EncryptedArtifactRef,
}

/// Everything the run gate reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunGate {
    pub scope_id: ScopeId,
    pub scope_epoch: ScopeEpoch,
    pub lease: Option<ScopeLease>,
    pub backup: Option<VerifiedBackupProof>,
    /// Whether the inventory declared the whole scope complete for
    /// this epoch. Without it the watermark cannot move.
    pub scope_complete: bool,
}

/// Why a run is blocked before any provider call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockReason {
    /// The run does not hold the scope's exclusive lease.
    ScopeNotOwned,
    /// No verified backup proof for this scope and epoch.
    NoVerifiedBackup,
    /// `run_created` could not be made durable.
    JournalFailed,
    /// The run ID is not an opaque reference.
    InvalidRunId,
}

// ---------------------------------------------------------------
// Work items
// ---------------------------------------------------------------

/// One item's approved effect, as the step-8 applier takes it.
pub enum Effect<'a> {
    Create(CreateInput<'a>),
    Update(UpdateInput<'a>),
    Retire(RetireInput<'a>),
}

impl Effect<'_> {
    fn plan(&self) -> &Plan {
        match self {
            Effect::Create(i) => i.plan,
            Effect::Update(i) => i.plan,
            Effect::Retire(i) => i.plan,
        }
    }
}

/// The parts of an item base the effect does not decide.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BaseTemplate {
    /// The source peer's binding the plan was made against.
    pub source: NativeBinding,
    pub scope_epoch: ScopeEpoch,
    pub mapping_version: MappingVersion,
    pub policy_version: PolicyVersion,
    /// The encrypted payload reference the new base rests on.
    pub payload_ref: EncryptedArtifactRef,
    /// The field catalog both readbacks projected.
    pub field_catalog: Vec<String>,
}

/// One item of the declared scope with its approved effect.
pub struct WorkItem<'a> {
    pub logical_id: LogicalId,
    pub base: BaseTemplate,
    pub effect: Effect<'a>,
}

// ---------------------------------------------------------------
// Results
// ---------------------------------------------------------------

/// Why an item was rejected before its effect ran.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemRejection {
    /// The effect's plan does not name this item.
    PlanItemMismatch,
    /// The item base is for another scope epoch than the run.
    ScopeEpochMismatch,
    /// The item appears twice in one run.
    Duplicate,
}

/// What happened to one item in one run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ItemResult {
    /// Verified and checkpointed in this run.
    Committed(Box<VerifiedItemBase>),
    /// Committed by an earlier run for this exact plan; no provider
    /// call was made.
    AlreadyCommitted,
    /// Not verified: the old base stays.
    Uncommitted(ApplyOutcome),
    /// Verified, but the checkpoint (or its event) was not durable.
    /// The old base stays; the next run commits without any write.
    CheckpointFailed,
    Rejected(ItemRejection),
}

impl ItemResult {
    pub fn is_committed(&self) -> bool {
        matches!(
            self,
            ItemResult::Committed(_) | ItemResult::AlreadyCommitted
        )
    }
}

/// How the run ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunStatus {
    /// The whole declared scope resolved; the watermark advanced.
    Completed(ScopeWatermark),
    /// Some items committed, others did not, or the scope was not
    /// declared complete. The watermark did not move.
    Partial,
    Blocked(BlockReason),
}

/// The report of one run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunReport {
    pub run_id: String,
    pub status: RunStatus,
    pub items: Vec<(LogicalId, ItemResult)>,
    /// Checkpoint events still waiting for the outbox.
    pub outbox_pending: usize,
}

impl RunReport {
    pub fn committed(&self) -> usize {
        self.items.iter().filter(|(_, r)| r.is_committed()).count()
    }
}

// ---------------------------------------------------------------
// Durable executor state
// ---------------------------------------------------------------

/// What the executor keeps between runs: the step-8 apply state
/// (with its step-4 ledger), which item was committed for which plan
/// digest, which events are journaled, the outbox backlog and the
/// scope watermark. The caller persists it; a restart resumes from
/// it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExecutorState {
    pub apply: ApplyState,
    committed: BTreeMap<String, String>,
    journaled: BTreeSet<String>,
    outbox_pending: Vec<EventRecord>,
    watermark: Option<ScopeWatermark>,
}

impl ExecutorState {
    pub fn new() -> ExecutorState {
        ExecutorState::default()
    }

    /// The scope watermark, separate from every item base.
    pub fn watermark(&self) -> Option<&ScopeWatermark> {
        self.watermark.as_ref()
    }

    /// Whether `item` is committed for the plan with `plan_digest`.
    pub fn is_committed(&self, item: &LogicalId, plan_digest: &str) -> bool {
        self.committed.get(item.as_str()).map(String::as_str) == Some(plan_digest)
    }

    pub fn outbox_pending(&self) -> usize {
        self.outbox_pending.len()
    }
}

/// Deliver the pending checkpoint events to the outbox. Takes no
/// provider handle: outbox lag can never replay a provider effect.
/// Returns how many were delivered; the rest stay pending.
pub fn drain_outbox(state: &mut ExecutorState, outbox: &dyn OutboxPort) -> usize {
    let mut delivered = 0;
    let mut remaining = Vec::new();
    for event in std::mem::take(&mut state.outbox_pending) {
        if outbox.enqueue(&event).is_ok() {
            delivered += 1;
        } else {
            remaining.push(event);
        }
    }
    state.outbox_pending = remaining;
    delivered
}

fn is_opaque_ref(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.as_bytes()
            .first()
            .copied()
            .is_some_and(|b| b.is_ascii_alphanumeric())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b':' | b'-'))
}

fn plan_names_item(plan: &Plan, item: &LogicalId) -> bool {
    let bytes = plan.canonical_bytes();
    let wanted = format!("item:{}", item.as_str());
    std::str::from_utf8(&bytes)
        .map(|text| {
            let items: Vec<&str> = text.lines().filter(|l| l.starts_with("item:")).collect();
            items.len() == 1 && items[0] == wanted
        })
        .unwrap_or(false)
}

// ---------------------------------------------------------------
// The executor
// ---------------------------------------------------------------

/// Runs one reconciliation run against one target provider.
pub struct Executor<'a, T> {
    journal: &'a dyn JournalPort,
    checkpoints: &'a dyn CheckpointPort,
    outbox: &'a dyn OutboxPort,
    target: &'a T,
    run_id: String,
}

impl<'a, T> Executor<'a, T>
where
    T: NativeUpdatePort + ItemReadPort + CounterpartCreatePort,
{
    pub fn new(
        journal: &'a dyn JournalPort,
        checkpoints: &'a dyn CheckpointPort,
        outbox: &'a dyn OutboxPort,
        target: &'a T,
        run_id: impl Into<String>,
    ) -> Executor<'a, T> {
        Executor {
            journal,
            checkpoints,
            outbox,
            target,
            run_id: run_id.into(),
        }
    }

    fn journal_once(&self, state: &mut ExecutorState, event: EventRecord) -> Result<(), PortError> {
        if state.journaled.contains(&event.event_id) {
            return Ok(());
        }
        self.journal.append(&event)?;
        state.journaled.insert(event.event_id);
        Ok(())
    }

    fn event(&self, id: String, kind: EventKind, item: Option<&LogicalId>) -> EventRecord {
        let mut meta = EventMeta::default();
        if !kind.is_observational() {
            meta.plan_digest = Some(synthetic_plan_digest(&self.run_id));
        }
        EventRecord {
            event_id: id,
            run_id: self.run_id.clone(),
            kind,
            item: item.cloned(),
            meta,
        }
    }

    fn blocked(&self, state: &ExecutorState, reason: BlockReason) -> RunReport {
        RunReport {
            run_id: self.run_id.clone(),
            status: RunStatus::Blocked(reason),
            items: Vec::new(),
            outbox_pending: state.outbox_pending.len(),
        }
    }

    fn gate(&self, gate: &RunGate) -> Result<(), BlockReason> {
        if !is_opaque_ref(&self.run_id) {
            return Err(BlockReason::InvalidRunId);
        }
        let owned = gate
            .lease
            .as_ref()
            .is_some_and(|l| l.scope_id == gate.scope_id && l.holder_run_id == self.run_id);
        if !owned {
            return Err(BlockReason::ScopeNotOwned);
        }
        let backed_up = gate
            .backup
            .as_ref()
            .is_some_and(|b| b.scope_id == gate.scope_id && b.scope_epoch == gate.scope_epoch);
        if !backed_up {
            return Err(BlockReason::NoVerifiedBackup);
        }
        Ok(())
    }

    /// Run the declared scope. `items` must list every item of the
    /// scope for the watermark to move.
    pub fn run(
        &self,
        state: &mut ExecutorState,
        gate: &RunGate,
        items: Vec<WorkItem<'_>>,
    ) -> RunReport {
        if let Err(reason) = self.gate(gate) {
            return self.blocked(state, reason);
        }
        let created = self.event(format!("rc-{}", self.run_id), EventKind::RunCreated, None);
        if self.journal_once(state, created).is_err() {
            return self.blocked(state, BlockReason::JournalFailed);
        }

        let applier = Applier::new(self.journal, self.run_id.clone());
        let mut seen = BTreeSet::new();
        let mut results = Vec::with_capacity(items.len());
        for work in items {
            let item = work.logical_id.clone();
            let result = self.run_item(state, &applier, gate, &mut seen, work);
            results.push((item, result));
        }

        // Outbox delivery is best effort and independent of items.
        drain_outbox(state, self.outbox);

        let all_committed = results.iter().all(|(_, r)| r.is_committed());
        let status = if gate.scope_complete && all_committed {
            self.complete(state, gate)
        } else {
            RunStatus::Partial
        };
        RunReport {
            run_id: self.run_id.clone(),
            status,
            items: results,
            outbox_pending: state.outbox_pending.len(),
        }
    }

    fn complete(&self, state: &mut ExecutorState, gate: &RunGate) -> RunStatus {
        let done = self.event(format!("rd-{}", self.run_id), EventKind::RunCompleted, None);
        if self.journal_once(state, done).is_err() {
            return RunStatus::Partial;
        }
        let prefix = match self.journal.prefix_len() {
            Ok(p) => p,
            Err(_) => return RunStatus::Partial,
        };
        let watermark = ScopeWatermark {
            scope_id: gate.scope_id.clone(),
            scope_epoch: gate.scope_epoch,
            complete_event_prefix_len: prefix,
        };
        state.watermark = Some(watermark.clone());
        RunStatus::Completed(watermark)
    }

    fn run_item(
        &self,
        state: &mut ExecutorState,
        applier: &Applier<'_>,
        gate: &RunGate,
        seen: &mut BTreeSet<String>,
        work: WorkItem<'_>,
    ) -> ItemResult {
        let item = work.logical_id.clone();
        if !seen.insert(item.as_str().to_string()) {
            return ItemResult::Rejected(ItemRejection::Duplicate);
        }
        let plan_digest = work.effect.plan().digest();
        if !plan_names_item(work.effect.plan(), &item) {
            return ItemResult::Rejected(ItemRejection::PlanItemMismatch);
        }
        if work.base.scope_epoch != gate.scope_epoch {
            return ItemResult::Rejected(ItemRejection::ScopeEpochMismatch);
        }
        // A committed item makes no provider call at all.
        if state.is_committed(&item, &plan_digest) {
            return ItemResult::AlreadyCommitted;
        }
        let outcome = match work.effect {
            Effect::Create(input) => applier.apply_create(&mut state.apply, self.target, &input),
            Effect::Update(input) => applier.apply_update(&mut state.apply, self.target, input),
            Effect::Retire(input) => applier.apply_retirement(&mut state.apply, self.target, input),
        };
        let receipt = match outcome {
            ApplyOutcome::Verified(receipt) => receipt,
            other => return ItemResult::Uncommitted(other),
        };
        self.commit(state, &item, &plan_digest, &work.base, receipt.binding)
    }

    fn commit(
        &self,
        state: &mut ExecutorState,
        item: &LogicalId,
        plan_digest: &str,
        template: &BaseTemplate,
        target: NativeBinding,
    ) -> ItemResult {
        let prefix = match self.journal.prefix_len() {
            Ok(p) => p,
            Err(_) => return ItemResult::CheckpointFailed,
        };
        let digest = field_catalog_digest(&template.field_catalog);
        let base = VerifiedItemBase {
            logical_id: item.clone(),
            source: template.source.clone(),
            target: target.clone(),
            scope_epoch: template.scope_epoch,
            mapping_version: template.mapping_version,
            policy_version: template.policy_version,
            payload_ref: template.payload_ref.clone(),
            event_prefix_len: prefix,
            source_readback: ReadbackProof {
                binding: template.source.clone(),
                field_catalog_digest: digest.clone(),
            },
            target_readback: ReadbackProof {
                binding: target,
                field_catalog_digest: digest,
            },
        };
        if self.checkpoints.commit_item_base(&base).is_err() {
            return ItemResult::CheckpointFailed;
        }
        let id = format!(
            "ic-{}",
            sha256_hex(format!("{}\n{}", item.as_str(), plan_digest).as_bytes())
        );
        let event = self.event(id, EventKind::ItemCheckpointed, Some(item));
        if self.journal_once(state, event.clone()).is_err() {
            return ItemResult::CheckpointFailed;
        }
        state
            .committed
            .insert(item.as_str().to_string(), plan_digest.to_string());
        state.outbox_pending.push(event);
        ItemResult::Committed(Box::new(base))
    }
}

// ---------------------------------------------------------------
// Fakes
// ---------------------------------------------------------------

/// An in-memory checkpoint store with fail injection. Synthetic only.
#[derive(Default)]
pub struct MemCheckpointStore {
    inner: Mutex<MemCheckpointInner>,
}

#[derive(Default)]
struct MemCheckpointInner {
    bases: BTreeMap<String, VerifiedItemBase>,
    commits: usize,
    failing: bool,
}

impl MemCheckpointStore {
    pub fn new() -> MemCheckpointStore {
        MemCheckpointStore::default()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, MemCheckpointInner> {
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn set_failing(&self, failing: bool) {
        self.lock().failing = failing;
    }

    /// Successful commits so far.
    pub fn commit_count(&self) -> usize {
        self.lock().commits
    }

    /// The logical IDs with a committed base.
    pub fn committed_items(&self) -> BTreeSet<String> {
        self.lock().bases.keys().cloned().collect()
    }
}

impl CheckpointPort for MemCheckpointStore {
    fn commit_item_base(&self, base: &VerifiedItemBase) -> Result<(), PortError> {
        let mut inner = self.lock();
        if inner.failing {
            return Err(PortError("checkpoint transaction failed".to_string()));
        }
        inner
            .bases
            .insert(base.logical_id.as_str().to_string(), base.clone());
        inner.commits += 1;
        Ok(())
    }

    fn load_item_base(&self, item: &LogicalId) -> Result<Option<VerifiedItemBase>, PortError> {
        Ok(self.lock().bases.get(item.as_str()).cloned())
    }
}

/// An in-memory outbox sink that deduplicates by event ID, with an
/// outage switch. Synthetic only.
#[derive(Default)]
pub struct FakeOutbox {
    inner: Mutex<FakeOutboxInner>,
}

#[derive(Default)]
struct FakeOutboxInner {
    delivered: BTreeSet<String>,
    attempts: usize,
    down: bool,
}

impl FakeOutbox {
    pub fn new() -> FakeOutbox {
        FakeOutbox::default()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, FakeOutboxInner> {
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn set_down(&self, down: bool) {
        self.lock().down = down;
    }

    /// Distinct event IDs the sink holds.
    pub fn delivered(&self) -> BTreeSet<String> {
        self.lock().delivered.clone()
    }

    /// Delivery attempts, failed ones included.
    pub fn attempts(&self) -> usize {
        self.lock().attempts
    }
}

impl OutboxPort for FakeOutbox {
    fn enqueue(&self, event: &EventRecord) -> Result<(), PortError> {
        let mut inner = self.lock();
        inner.attempts += 1;
        if inner.down {
            return Err(PortError("metadata sink unavailable".to_string()));
        }
        inner.delivered.insert(event.event_id.clone());
        Ok(())
    }

    fn pending_count(&self) -> Result<u64, PortError> {
        Ok(0)
    }
}

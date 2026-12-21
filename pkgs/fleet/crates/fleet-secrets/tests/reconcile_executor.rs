//! REC-06 resumable executor tests (issue #18369, plan step 9).
//!
//! Oracles, per the plan: the fake provider's call trace and
//! per-item update counters, the checkpoint store's committed set,
//! the outbox sink's delivered set, and an independent reducer over
//! the journal's events. A committed item makes no provider call on
//! a restart; outbox lag never replays an effect; the scope
//! watermark moves only when the whole declared scope resolved.
//!
//! Red state before this slice: `reconcile::executor` was the inert
//! step-1 placeholder (only an `OWNING_STEP` constant), so
//! `ninety_nine_commits_one_conflict_restart_replays_no_verified_effects`
//! and `outbox_lag_cannot_reapply_item` could not compile against
//! it. That was the recorded failing state.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

use fleet_secrets::SecretValue;
use fleet_secrets::reconcile::apply::{
    ApplyCall, ApplyConflict, ApplyOutcome, FakeApplyProvider, HistoryProof, ItemProjection,
    UPDATE_OPERATION, UpdateInput,
};
use fleet_secrets::reconcile::contract::{
    EncryptedArtifactRef, EventKind, EventRecord, FieldValue, GuardLevel, JournalPort, LogicalId,
    MappingVersion, Plan, PlanApproval, PlannedEffect, PolicyVersion, PortError, ScopeEpoch,
    ScopeId,
};
use fleet_secrets::reconcile::executor::{
    BaseTemplate, BlockReason, Effect, Executor, ExecutorState, FakeOutbox, ItemRejection,
    ItemResult, MemCheckpointStore, RunGate, RunReport, RunStatus, ScopeLease, VerifiedBackupProof,
    WorkItem, drain_outbox, field_catalog_digest,
};
use fleet_secrets::reconcile::guards::{GuardEvidence, LookupCapabilities, LookupKind};
use fleet_secrets::reconcile::history::{
    FakeHistoryReplica, HistoryDate, HistoryMirror, HistoryReason, HistoryRecord, HistoryState,
    PriorValue, ReceiptKey, VerifiedHistory,
};
use fleet_secrets::reconcile::journal::OsNonceSource;

/// A journal fake: duplicate event IDs are refused like the real
/// journal does, and every append from `fail_from` on fails.
#[derive(Default)]
struct VecJournal {
    events: Mutex<Vec<EventRecord>>,
    fail_from: Mutex<Option<usize>>,
    attempts: Mutex<usize>,
}

impl VecJournal {
    fn failing_from(n: usize) -> VecJournal {
        let journal = VecJournal::default();
        *journal.fail_from.lock().unwrap() = Some(n);
        journal
    }
    fn heal(&self) {
        *self.fail_from.lock().unwrap() = None;
    }
    fn events(&self) -> Vec<EventRecord> {
        self.events.lock().unwrap().clone()
    }
}

impl JournalPort for VecJournal {
    fn append(&self, event: &EventRecord) -> Result<u64, PortError> {
        let mut attempts = self.attempts.lock().unwrap();
        let n = *attempts;
        *attempts += 1;
        if self.fail_from.lock().unwrap().is_some_and(|from| n >= from) {
            return Err(PortError("fsync failed".to_string()));
        }
        let mut events = self.events.lock().unwrap();
        if events.iter().any(|e| e.event_id == event.event_id) {
            return Err(PortError("duplicate event id".to_string()));
        }
        events.push(event.clone());
        Ok(events.len() as u64)
    }
    fn prefix_len(&self) -> Result<u64, PortError> {
        Ok(self.events.lock().unwrap().len() as u64)
    }
}

const CATALOG: [&str; 3] = ["password", "url", "autofill"];

fn present(s: &str) -> FieldValue {
    FieldValue::Present(SecretValue::from_resolved(s.to_string()))
}

fn authoritative() -> LookupCapabilities {
    LookupCapabilities {
        lookup: LookupKind::Authoritative,
        ..LookupCapabilities::default()
    }
}

fn atomic_evidence() -> Vec<GuardEvidence> {
    vec![GuardEvidence::ProviderPrimitive {
        level: GuardLevel::AtomicPrecondition,
        operation: UPDATE_OPERATION.to_string(),
        evidence_version: 1,
    }]
}

fn scope_id() -> ScopeId {
    ScopeId::new("scope-a")
}

/// A gate the run `run_id` passes: it holds the scope lease and a
/// verified backup for the run's epoch exists.
fn gate(run_id: &str, scope_complete: bool) -> RunGate {
    RunGate {
        scope_id: scope_id(),
        scope_epoch: ScopeEpoch(1),
        lease: Some(ScopeLease {
            scope_id: scope_id(),
            holder_run_id: run_id.to_string(),
        }),
        backup: Some(VerifiedBackupProof {
            scope_id: scope_id(),
            scope_epoch: ScopeEpoch(1),
            manifest: EncryptedArtifactRef::new("backup-1", "ef".repeat(32)),
        }),
        scope_complete,
    }
}

/// One item of the scope: its seeded target, verified history and
/// approved one-field password update.
struct Fixture {
    item: LogicalId,
    pre: ItemProjection,
    record: HistoryRecord,
    verified: VerifiedHistory,
    plan: Plan,
    approval: PlanApproval,
}

fn mirrored(record: &HistoryRecord) -> VerifiedHistory {
    let journal = VecJournal::default();
    let key = ReceiptKey::new(1, [7u8; 32]);
    let op = FakeHistoryReplica::new("op");
    let bws = FakeHistoryReplica::new("bws");
    let mut state = HistoryState::new();
    let report = HistoryMirror::new(&journal, &key, &OsNonceSource, "run-h")
        .unwrap()
        .with_replica("op", &op, authoritative())
        .unwrap()
        .with_replica("bws", &bws, authoritative())
        .unwrap()
        .mirror(&mut state, record, &["op", "bws"])
        .unwrap();
    report.authorization().cloned().unwrap()
}

fn fixtures(target: &FakeApplyProvider, n: usize) -> Vec<Fixture> {
    (1..=n)
        .map(|i| {
            let item = LogicalId::new(format!("item-{i:03}"));
            let pre = target.seed(vec![
                ("password", present(&format!("old-secret-{i}"))),
                ("url", present("https://login.example.invalid")),
                ("autofill", present("on")),
                ("x-unknown-section", present("keep-me")),
            ]);
            let record = HistoryRecord::new(
                item.clone(),
                HistoryReason::RetiredSuperseded,
                HistoryDate::parse("2026-12-02").unwrap(),
                pre.binding.clone(),
                PriorValue::Recoverable(EncryptedArtifactRef::new(
                    format!("snap-{i}"),
                    "ab".repeat(32),
                )),
            )
            .unwrap();
            let verified = mirrored(&record);
            let plan = Plan::new(
                format!("plan-{i}"),
                item.clone(),
                vec![PlannedEffect::UpdateNativeField {
                    binding: pre.binding.clone(),
                    field_id: "password".to_string(),
                }],
                CATALOG.iter().map(|s| s.to_string()).collect(),
                vec!["op".to_string(), "bws".to_string()],
                4,
                10,
                ScopeEpoch(1),
                MappingVersion(1),
                PolicyVersion(1),
            );
            let approval = PlanApproval {
                plan_id: plan.plan_id().to_string(),
                plan_digest: plan.digest(),
                approver: "reviewer-1".to_string(),
            };
            Fixture {
                item,
                pre,
                record,
                verified,
                plan,
                approval,
            }
        })
        .collect()
}

fn template(f: &Fixture) -> BaseTemplate {
    BaseTemplate {
        source: f.pre.binding.clone(),
        scope_epoch: ScopeEpoch(1),
        mapping_version: MappingVersion(1),
        policy_version: PolicyVersion(1),
        payload_ref: EncryptedArtifactRef::new("payload-1", "cd".repeat(32)),
        field_catalog: CATALOG.iter().map(|s| s.to_string()).collect(),
    }
}

fn new_value(f: &Fixture) -> FieldValue {
    present(&format!("new-{}", f.item.as_str()))
}

fn work<'a>(f: &'a Fixture, evidence: &'a [GuardEvidence]) -> WorkItem<'a> {
    WorkItem {
        logical_id: f.item.clone(),
        base: template(f),
        effect: Effect::Update(UpdateInput {
            plan: &f.plan,
            approval: &f.approval,
            preflight: &f.pre,
            field_id: "password",
            value: new_value(f),
            other_peers: Vec::new(),
            evidence,
            weaker: None,
            history: Some(HistoryProof {
                record: &f.record,
                verified: &f.verified,
            }),
            caps: authoritative(),
        }),
    }
}

fn works<'a>(fx: &'a [Fixture], evidence: &'a [GuardEvidence]) -> Vec<WorkItem<'a>> {
    fx.iter().map(|f| work(f, evidence)).collect()
}

#[allow(clippy::too_many_arguments)]
fn run(
    journal: &VecJournal,
    checkpoints: &MemCheckpointStore,
    outbox: &FakeOutbox,
    target: &FakeApplyProvider,
    state: &mut ExecutorState,
    run_id: &str,
    scope_complete: bool,
    items: Vec<WorkItem<'_>>,
) -> RunReport {
    Executor::new(journal, checkpoints, outbox, target, run_id).run(
        state,
        &gate(run_id, scope_complete),
        items,
    )
}

/// Update calls the target received for one native ID.
fn updates_for(target: &FakeApplyProvider, f: &Fixture) -> usize {
    let id = f.pre.binding.native_id.as_str();
    target
        .calls()
        .iter()
        .filter(|c| matches!(c, ApplyCall::Update { native_id, .. } if native_id == id))
        .count()
}

/// An independent reducer over the journal: an item is committed
/// iff an `item_checkpointed` event names it and a
/// `readback_verified` event for it came first. Panics if any item
/// was accepted twice (a replayed effect).
fn reduce(events: &[EventRecord]) -> BTreeSet<String> {
    let mut verified = BTreeSet::new();
    let mut committed = BTreeSet::new();
    let mut accepted: BTreeMap<String, usize> = BTreeMap::new();
    for e in events {
        let Some(item) = e.item.as_ref().map(|i| i.as_str().to_string()) else {
            continue;
        };
        match e.kind {
            EventKind::WriteAccepted => *accepted.entry(item).or_default() += 1,
            EventKind::ReadbackVerified => {
                verified.insert(item);
            }
            EventKind::ItemCheckpointed => {
                assert!(verified.contains(&item), "{item} checkpointed unverified");
                committed.insert(item);
            }
            _ => {}
        }
    }
    for (item, n) in accepted {
        assert_eq!(n, 1, "{item} accepted {n} times");
    }
    committed
}

#[test]
fn ninety_nine_commits_one_conflict_restart_replays_no_verified_effects() {
    let journal = VecJournal::default();
    let checkpoints = MemCheckpointStore::new();
    let outbox = FakeOutbox::new();
    let target = FakeApplyProvider::new(GuardLevel::AtomicPrecondition, authoritative());
    let fx = fixtures(&target, 100);
    // Item 100 is edited outside Fleet after its plan was made.
    let last = &fx[99];
    target.external_edit(&last.pre.binding.native_id, "autofill", present("off"));
    let evidence = atomic_evidence();
    let mut state = ExecutorState::new();

    let report = run(
        &journal,
        &checkpoints,
        &outbox,
        &target,
        &mut state,
        "run-1",
        true,
        works(&fx, &evidence),
    );
    assert_eq!(report.status, RunStatus::Partial);
    assert_eq!(report.committed(), 99);
    assert!(matches!(
        &report.items[99].1,
        ItemResult::Uncommitted(ApplyOutcome::Conflict(ApplyConflict::Revision { .. }))
    ));
    for (item, result) in &report.items[..99] {
        match result {
            ItemResult::Committed(base) => {
                assert_eq!(&base.logical_id, item);
                assert_eq!(base.scope_epoch, ScopeEpoch(1));
                let digest = field_catalog_digest(
                    &CATALOG.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
                );
                assert_eq!(base.target_readback.field_catalog_digest, digest);
                assert_eq!(base.source_readback.field_catalog_digest, digest);
            }
            other => panic!("{item:?}: {other:?}"),
        }
    }
    assert!(state.watermark().is_none());
    assert_eq!(target.update_count(), 99);
    for f in &fx[..99] {
        assert_eq!(updates_for(&target, f), 1);
        let stored = target.item(&f.pre.binding.native_id).unwrap();
        assert_eq!(stored.fields.get("password"), Some(&new_value(f)));
        assert_eq!(stored.fields.get("autofill"), Some(&present("on")));
        assert_eq!(
            stored.fields.get("x-unknown-section"),
            Some(&present("keep-me"))
        );
        assert_eq!(stored.binding.native_id, f.pre.binding.native_id);
    }
    // The conflicting item keeps the outside edit and its secret.
    let stored = target.item(&last.pre.binding.native_id).unwrap();
    assert_eq!(stored.fields.get("autofill"), Some(&present("off")));
    assert_eq!(
        stored.fields.get("password"),
        Some(&present("old-secret-100"))
    );
    assert_eq!(reduce(&journal.events()), checkpoints.committed_items());
    assert_eq!(checkpoints.committed_items().len(), 99);

    // Restart: a new run, holding the lease, resumes from the
    // persisted state. The 99 committed items make no provider call.
    let calls_before = target.calls().len();
    let commits_before = checkpoints.commit_count();
    let report = run(
        &journal,
        &checkpoints,
        &outbox,
        &target,
        &mut state,
        "run-2",
        true,
        works(&fx, &evidence),
    );
    assert_eq!(report.status, RunStatus::Partial);
    assert!(
        report.items[..99]
            .iter()
            .all(|(_, r)| *r == ItemResult::AlreadyCommitted)
    );
    assert!(matches!(
        &report.items[99].1,
        ItemResult::Uncommitted(ApplyOutcome::Conflict(_))
    ));
    // Only the conflicting item was read again; nothing was written.
    let new_calls: Vec<ApplyCall> = target.calls()[calls_before..].to_vec();
    assert_eq!(
        new_calls,
        vec![ApplyCall::Read {
            native_id: last.pre.binding.native_id.as_str().to_string()
        }]
    );
    assert_eq!(target.update_count(), 99);
    assert_eq!(checkpoints.commit_count(), commits_before);
    assert!(state.watermark().is_none());
    assert_eq!(reduce(&journal.events()), checkpoints.committed_items());
}

#[test]
fn outbox_lag_cannot_reapply_item() {
    let journal = VecJournal::default();
    let checkpoints = MemCheckpointStore::new();
    let outbox = FakeOutbox::new();
    outbox.set_down(true);
    let target = FakeApplyProvider::new(GuardLevel::AtomicPrecondition, authoritative());
    let fx = fixtures(&target, 3);
    let evidence = atomic_evidence();
    let mut state = ExecutorState::new();

    let report = run(
        &journal,
        &checkpoints,
        &outbox,
        &target,
        &mut state,
        "run-1",
        false,
        works(&fx, &evidence),
    );
    // Items commit although the outbox is down.
    assert_eq!(report.committed(), 3);
    assert_eq!(report.outbox_pending, 3);
    assert_eq!(state.outbox_pending(), 3);
    assert!(outbox.delivered().is_empty());
    assert_eq!(target.update_count(), 3);

    // A rerun while the outbox lags makes no provider call at all.
    let calls_before = target.calls().len();
    let report = run(
        &journal,
        &checkpoints,
        &outbox,
        &target,
        &mut state,
        "run-2",
        false,
        works(&fx, &evidence),
    );
    assert!(
        report
            .items
            .iter()
            .all(|(_, r)| *r == ItemResult::AlreadyCommitted)
    );
    assert_eq!(target.calls().len(), calls_before);
    assert_eq!(report.outbox_pending, 3);

    // The outbox recovers; draining delivers each checkpoint event
    // once and touches no provider.
    outbox.set_down(false);
    assert_eq!(drain_outbox(&mut state, &outbox), 3);
    assert_eq!(state.outbox_pending(), 0);
    assert_eq!(drain_outbox(&mut state, &outbox), 0);
    let delivered = outbox.delivered();
    assert_eq!(delivered.len(), 3);
    assert!(delivered.iter().all(|id| id.starts_with("ic-")));
    let checkpointed: BTreeSet<String> = journal
        .events()
        .iter()
        .filter(|e| e.kind == EventKind::ItemCheckpointed)
        .map(|e| e.event_id.clone())
        .collect();
    assert_eq!(delivered, checkpointed);
    assert_eq!(target.calls().len(), calls_before);
    assert_eq!(target.update_count(), 3);
}

#[test]
fn run_without_lease_or_backup_is_blocked_before_any_call() {
    let checkpoints = MemCheckpointStore::new();
    let outbox = FakeOutbox::new();
    let target = FakeApplyProvider::new(GuardLevel::AtomicPrecondition, authoritative());
    let fx = fixtures(&target, 2);
    let evidence = atomic_evidence();

    let no_lease = RunGate {
        lease: None,
        ..gate("run-1", true)
    };
    let other_holder = RunGate {
        lease: Some(ScopeLease {
            scope_id: scope_id(),
            holder_run_id: "run-9".to_string(),
        }),
        ..gate("run-1", true)
    };
    let other_scope_lease = RunGate {
        lease: Some(ScopeLease {
            scope_id: ScopeId::new("scope-b"),
            holder_run_id: "run-1".to_string(),
        }),
        ..gate("run-1", true)
    };
    let no_backup = RunGate {
        backup: None,
        ..gate("run-1", true)
    };
    let old_backup = RunGate {
        backup: Some(VerifiedBackupProof {
            scope_id: scope_id(),
            scope_epoch: ScopeEpoch(0),
            manifest: EncryptedArtifactRef::new("backup-0", "ef".repeat(32)),
        }),
        ..gate("run-1", true)
    };
    let cases = [
        (no_lease, BlockReason::ScopeNotOwned),
        (other_holder, BlockReason::ScopeNotOwned),
        (other_scope_lease, BlockReason::ScopeNotOwned),
        (no_backup, BlockReason::NoVerifiedBackup),
        (old_backup, BlockReason::NoVerifiedBackup),
    ];
    for (g, reason) in cases {
        let journal = VecJournal::default();
        let mut state = ExecutorState::new();
        let report = Executor::new(&journal, &checkpoints, &outbox, &target, "run-1").run(
            &mut state,
            &g,
            works(&fx, &evidence),
        );
        assert_eq!(report.status, RunStatus::Blocked(reason));
        assert!(report.items.is_empty());
        assert!(journal.events().is_empty());
    }

    // A run ID that is not an opaque reference.
    let journal = VecJournal::default();
    let mut state = ExecutorState::new();
    let report = Executor::new(&journal, &checkpoints, &outbox, &target, "run 1").run(
        &mut state,
        &gate("run 1", true),
        works(&fx, &evidence),
    );
    assert_eq!(report.status, RunStatus::Blocked(BlockReason::InvalidRunId));

    // `run_created` cannot be made durable.
    let journal = VecJournal::failing_from(0);
    let mut state = ExecutorState::new();
    let report = run(
        &journal,
        &checkpoints,
        &outbox,
        &target,
        &mut state,
        "run-1",
        true,
        works(&fx, &evidence),
    );
    assert_eq!(
        report.status,
        RunStatus::Blocked(BlockReason::JournalFailed)
    );

    assert!(target.calls().is_empty());
    assert_eq!(checkpoints.commit_count(), 0);
    assert_eq!(outbox.attempts(), 0);
}

#[test]
fn watermark_moves_only_when_whole_declared_scope_commits() {
    let journal = VecJournal::default();
    let checkpoints = MemCheckpointStore::new();
    let outbox = FakeOutbox::new();
    let target = FakeApplyProvider::new(GuardLevel::AtomicPrecondition, authoritative());
    let fx = fixtures(&target, 3);
    let evidence = atomic_evidence();
    let mut state = ExecutorState::new();

    // Every item commits, but the scope was not declared complete.
    let report = run(
        &journal,
        &checkpoints,
        &outbox,
        &target,
        &mut state,
        "run-1",
        false,
        works(&fx, &evidence),
    );
    assert_eq!(report.committed(), 3);
    assert_eq!(report.status, RunStatus::Partial);
    assert!(state.watermark().is_none());
    assert!(
        !journal
            .events()
            .iter()
            .any(|e| e.kind == EventKind::RunCompleted)
    );

    // The complete scope: the watermark moves, separate from the
    // item bases, and no provider call is made.
    let calls_before = target.calls().len();
    let report = run(
        &journal,
        &checkpoints,
        &outbox,
        &target,
        &mut state,
        "run-2",
        true,
        works(&fx, &evidence),
    );
    let watermark = match report.status {
        RunStatus::Completed(w) => w,
        other => panic!("expected completed, got {other:?}"),
    };
    assert_eq!(watermark.scope_id, scope_id());
    assert_eq!(watermark.scope_epoch, ScopeEpoch(1));
    assert_eq!(
        watermark.complete_event_prefix_len,
        journal.events().len() as u64
    );
    assert_eq!(state.watermark(), Some(&watermark));
    assert_eq!(
        journal.events().last().unwrap().kind,
        EventKind::RunCompleted
    );
    assert_eq!(target.calls().len(), calls_before);

    // A scope that leaves an item out of the run cannot complete
    // through a fresh state: the missing item is simply not resolved.
    let mut fresh = ExecutorState::new();
    let journal = VecJournal::default();
    let target = FakeApplyProvider::new(GuardLevel::AtomicPrecondition, authoritative());
    let fx = fixtures(&target, 2);
    let mut items = works(&fx, &evidence);
    // Item 2's work names item 1's plan: rejected, so not complete.
    let stray = work(&fx[0], &evidence);
    items[1] = WorkItem {
        logical_id: fx[1].item.clone(),
        ..stray
    };
    let report = run(
        &journal,
        &checkpoints,
        &outbox,
        &target,
        &mut fresh,
        "run-3",
        true,
        items,
    );
    assert_eq!(report.status, RunStatus::Partial);
    assert_eq!(
        report.items[1].1,
        ItemResult::Rejected(ItemRejection::PlanItemMismatch)
    );
    assert!(fresh.watermark().is_none());
}

#[test]
fn duplicate_and_wrong_epoch_items_are_rejected_without_calls() {
    let journal = VecJournal::default();
    let checkpoints = MemCheckpointStore::new();
    let outbox = FakeOutbox::new();
    let target = FakeApplyProvider::new(GuardLevel::AtomicPrecondition, authoritative());
    let fx = fixtures(&target, 2);
    let evidence = atomic_evidence();
    let mut state = ExecutorState::new();

    let mut wrong_epoch = work(&fx[1], &evidence);
    wrong_epoch.base.scope_epoch = ScopeEpoch(2);
    let items = vec![
        work(&fx[0], &evidence),
        work(&fx[0], &evidence),
        wrong_epoch,
    ];
    let report = run(
        &journal,
        &checkpoints,
        &outbox,
        &target,
        &mut state,
        "run-1",
        true,
        items,
    );
    assert!(report.items[0].1.is_committed());
    assert_eq!(
        report.items[1].1,
        ItemResult::Rejected(ItemRejection::Duplicate)
    );
    assert_eq!(
        report.items[2].1,
        ItemResult::Rejected(ItemRejection::ScopeEpochMismatch)
    );
    assert_eq!(report.status, RunStatus::Partial);
    assert_eq!(updates_for(&target, &fx[0]), 1);
    assert_eq!(updates_for(&target, &fx[1]), 0);
}

#[test]
fn checkpoint_failure_keeps_item_uncommitted_and_retries_commit_without_effects() {
    let journal = VecJournal::default();
    let checkpoints = MemCheckpointStore::new();
    checkpoints.set_failing(true);
    let outbox = FakeOutbox::new();
    let target = FakeApplyProvider::new(GuardLevel::AtomicPrecondition, authoritative());
    let fx = fixtures(&target, 3);
    let evidence = atomic_evidence();
    let mut state = ExecutorState::new();

    let report = run(
        &journal,
        &checkpoints,
        &outbox,
        &target,
        &mut state,
        "run-1",
        true,
        works(&fx, &evidence),
    );
    assert_eq!(report.status, RunStatus::Partial);
    assert!(
        report
            .items
            .iter()
            .all(|(_, r)| *r == ItemResult::CheckpointFailed)
    );
    assert!(checkpoints.committed_items().is_empty());
    assert!(
        fx.iter()
            .all(|f| !state.is_committed(&f.item, &f.plan.digest()))
    );
    assert_eq!(state.outbox_pending(), 0);
    assert_eq!(target.update_count(), 3);
    assert!(reduce(&journal.events()).is_empty());

    // The store recovers: the rerun commits every item from the
    // verified ledger with no provider call at all.
    checkpoints.set_failing(false);
    let calls_before = target.calls().len();
    let report = run(
        &journal,
        &checkpoints,
        &outbox,
        &target,
        &mut state,
        "run-2",
        true,
        works(&fx, &evidence),
    );
    assert!(matches!(report.status, RunStatus::Completed(_)));
    assert!(
        report
            .items
            .iter()
            .all(|(_, r)| matches!(r, ItemResult::Committed(_)))
    );
    assert_eq!(target.calls().len(), calls_before);
    assert_eq!(target.update_count(), 3);
    assert_eq!(checkpoints.commit_count(), 3);
    assert_eq!(reduce(&journal.events()), checkpoints.committed_items());
}

/// The journal fails from every prefix on, then heals. Whatever
/// prefix was durable, reruns converge to every item committed with
/// each provider effect landing exactly once.
#[test]
fn journal_outage_at_any_prefix_converges_without_replaying_effects() {
    const ITEMS: usize = 3;
    // run_created plus four events per item, plus run_completed.
    let total = 1 + 4 * ITEMS + 1;
    let evidence = atomic_evidence();
    for fail_from in 0..=total {
        let journal = VecJournal::failing_from(fail_from);
        let checkpoints = MemCheckpointStore::new();
        let outbox = FakeOutbox::new();
        let target = FakeApplyProvider::new(GuardLevel::AtomicPrecondition, authoritative());
        let fx = fixtures(&target, ITEMS);
        let mut state = ExecutorState::new();

        let first = run(
            &journal,
            &checkpoints,
            &outbox,
            &target,
            &mut state,
            "run-0",
            true,
            works(&fx, &evidence),
        );
        if fail_from < total {
            assert!(
                !matches!(first.status, RunStatus::Completed(_)),
                "fail_from {fail_from}: {first:?}"
            );
            assert!(state.watermark().is_none());
        }
        journal.heal();

        let mut completed = matches!(first.status, RunStatus::Completed(_));
        for attempt in 1..=4 {
            if completed {
                break;
            }
            let report = run(
                &journal,
                &checkpoints,
                &outbox,
                &target,
                &mut state,
                &format!("run-{attempt}"),
                true,
                works(&fx, &evidence),
            );
            completed = matches!(report.status, RunStatus::Completed(_));
        }
        assert!(completed, "fail_from {fail_from} did not converge");
        for f in &fx {
            assert_eq!(updates_for(&target, f), 1, "fail_from {fail_from}");
            let stored = target.item(&f.pre.binding.native_id).unwrap();
            assert_eq!(stored.fields.get("password"), Some(&new_value(f)));
            assert!(state.is_committed(&f.item, &f.plan.digest()));
        }
        assert_eq!(
            reduce(&journal.events()),
            checkpoints.committed_items(),
            "fail_from {fail_from}"
        );
        assert_eq!(checkpoints.committed_items().len(), ITEMS);
        assert!(state.watermark().is_some());
    }
}

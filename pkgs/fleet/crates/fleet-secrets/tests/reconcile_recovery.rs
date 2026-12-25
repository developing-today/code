//! REC-07b backup, replay and isolated restore tests (issue #18370,
//! plan step 10).
//!
//! The protected state is produced by the real step-9 executor over
//! the step-5 encrypted journal with an independent tail anchor.
//! Oracles, per the plan: a backup manifest the test builds itself
//! (its own SHA-256 of the journal bytes, the journal's own head, the
//! checkpoint store's bases), the executor's own report and state,
//! the journal's decoded events and the fake provider's call trace.
//! Restores are compared field by field (bases, watermark, versions,
//! operations, runs, outbox), not just for parser success. Corrupt,
//! torn, reordered and conflicting-ID journals, anchor rollback and
//! missing channels or keys all fail closed.
//!
//! Red state before this slice: `reconcile::recovery` was the inert
//! step-1 placeholder (only an `OWNING_STEP` constant), so
//! `restored_backup_cannot_overwrite_newer_provider_revision`,
//! `missing_key_or_anchor_cannot_report_restore_complete` and
//! `terminal_run_replay_appends_new_run` could not compile against
//! it. That was the recorded failing state.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use sha2::{Digest, Sha256};

use fleet_secrets::SecretValue;
use fleet_secrets::reconcile::apply::{
    Applier, ApplyConflict, ApplyOutcome, ApplyState, FakeApplyProvider, HistoryProof,
    ItemProjection, UPDATE_OPERATION, UpdateInput,
};
use fleet_secrets::reconcile::contract::{
    CheckpointPort, EncryptedArtifactRef, EventKind, EventMeta, EventRecord, FieldValue,
    GuardLevel, JournalPort, LogicalId, MappingVersion, NativeBinding, Plan, PlanApproval,
    PlannedEffect, PolicyVersion, RestorePort, ScopeEpoch, ScopeId, VerifiedItemBase,
    synthetic_plan_digest,
};
use fleet_secrets::reconcile::executor::{
    BaseTemplate, Effect, Executor, ExecutorState, FakeOutbox, MemCheckpointStore, RunGate,
    RunReport, RunStatus, ScopeLease, VerifiedBackupProof, WorkItem,
};
use fleet_secrets::reconcile::guards::{GuardEvidence, LookupCapabilities, LookupKind};
use fleet_secrets::reconcile::history::{
    FakeHistoryReplica, HistoryDate, HistoryMirror, HistoryReason, HistoryRecord, HistoryState,
    PriorValue, ReceiptKey, VerifiedHistory,
};
use fleet_secrets::reconcile::journal::{
    AnchorPort, AnchorStatus, EncryptedJournal, FRAME_HEADER_LEN, GENESIS_DIGEST, JournalConfig,
    JournalError, JournalKey, Keyring, MemAnchor, MemFrameStore, OsNonceSource, SecrecyScan,
    TailHead, canonical_envelope, event_digest, seal_frame,
};
use fleet_secrets::reconcile::recovery::{
    BackupChannels, BackupManifest, Channel, FreshAssessment, IsolatedRestore, MANIFEST_SCHEMA,
    OperationStage, ReplayError, RestoreError, RestoreMode, RestoreStatus, RunState, assess_fresh,
    base_digest, begin_replay_run, restore_isolated,
};

const JID: &str = "journal-rec";
const CATALOG: [&str; 3] = ["password", "url", "autofill"];

fn present(s: &str) -> FieldValue {
    FieldValue::Present(SecretValue::from_resolved(s.to_string()))
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn keyring() -> Keyring {
    Keyring::new(JournalKey::new(1, [3u8; 32]))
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
            manifest: EncryptedArtifactRef::new("backup-0", "ef".repeat(32)),
        }),
        scope_complete,
    }
}

/// One approved password update against a native binding.
struct Fixture {
    item: LogicalId,
    pre: ItemProjection,
    record: HistoryRecord,
    verified: VerifiedHistory,
    plan: Plan,
    approval: PlanApproval,
}

fn mirrored(record: &HistoryRecord) -> VerifiedHistory {
    let journal = MemJournal::default();
    let key = ReceiptKey::new(1, [7u8; 32]);
    let op = FakeHistoryReplica::new("op");
    let bws = FakeHistoryReplica::new("bws");
    let mut state = HistoryState::new();
    HistoryMirror::new(&journal, &key, &OsNonceSource, "run-h")
        .unwrap()
        .with_replica("op", &op, authoritative())
        .unwrap()
        .with_replica("bws", &bws, authoritative())
        .unwrap()
        .mirror(&mut state, record, &["op", "bws"])
        .unwrap()
        .authorization()
        .cloned()
        .unwrap()
}

/// A plain journal for the history mirror's own receipts.
#[derive(Default)]
struct MemJournal {
    events: std::sync::Mutex<Vec<EventRecord>>,
}

impl JournalPort for MemJournal {
    fn append(
        &self,
        event: &EventRecord,
    ) -> Result<u64, fleet_secrets::reconcile::contract::PortError> {
        let mut events = self.events.lock().unwrap();
        events.push(event.clone());
        Ok(events.len() as u64)
    }
    fn prefix_len(&self) -> Result<u64, fleet_secrets::reconcile::contract::PortError> {
        Ok(self.events.lock().unwrap().len() as u64)
    }
}

fn fixture(item: LogicalId, pre: ItemProjection, plan_id: &str) -> Fixture {
    let record = HistoryRecord::new(
        item.clone(),
        HistoryReason::RetiredSuperseded,
        HistoryDate::parse("2026-12-02").unwrap(),
        pre.binding.clone(),
        PriorValue::Recoverable(EncryptedArtifactRef::new(
            format!("snap-{plan_id}"),
            "ab".repeat(32),
        )),
    )
    .unwrap();
    let verified = mirrored(&record);
    let plan = Plan::new(
        plan_id,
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
}

fn new_value(f: &Fixture) -> FieldValue {
    present(&format!("new-{}", f.item.as_str()))
}

fn update_input<'a>(f: &'a Fixture, evidence: &'a [GuardEvidence]) -> UpdateInput<'a> {
    UpdateInput {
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
    }
}

fn work<'a>(f: &'a Fixture, evidence: &'a [GuardEvidence]) -> WorkItem<'a> {
    WorkItem {
        logical_id: f.item.clone(),
        base: BaseTemplate {
            source: f.pre.binding.clone(),
            scope_epoch: ScopeEpoch(1),
            mapping_version: MappingVersion(1),
            policy_version: PolicyVersion(1),
            payload_ref: EncryptedArtifactRef::new("payload-1", "cd".repeat(32)),
            field_catalog: CATALOG.iter().map(|s| s.to_string()).collect(),
        },
        effect: Effect::Update(update_input(f, evidence)),
    }
}

/// The protected local state a reconciliation left behind.
struct World {
    store: Arc<MemFrameStore>,
    anchor: Arc<MemAnchor>,
    journal: EncryptedJournal,
    checkpoints: MemCheckpointStore,
    outbox: FakeOutbox,
    target: FakeApplyProvider,
    fx: Vec<Fixture>,
    state: ExecutorState,
}

impl World {
    fn new(items: usize) -> World {
        let store = Arc::new(MemFrameStore::new());
        let anchor = Arc::new(MemAnchor::new());
        let journal = EncryptedJournal::open(JournalConfig {
            journal_id: JID.to_string(),
            store: Box::new(Arc::clone(&store)),
            keyring: keyring(),
            nonces: Box::new(OsNonceSource),
            anchor: Some(Box::new(Arc::clone(&anchor))),
            secrecy: SecrecyScan::none(),
        })
        .unwrap();
        let target = FakeApplyProvider::new(GuardLevel::AtomicPrecondition, authoritative());
        let fx = (1..=items)
            .map(|i| {
                let pre = target.seed(vec![
                    ("password", present(&format!("old-secret-{i}"))),
                    ("url", present("https://login.example.invalid")),
                    ("autofill", present("on")),
                    ("x-unknown-section", present("keep-me")),
                ]);
                fixture(
                    LogicalId::new(format!("item-{i:03}")),
                    pre,
                    &format!("plan-{i}"),
                )
            })
            .collect();
        World {
            store,
            anchor,
            journal,
            checkpoints: MemCheckpointStore::new(),
            outbox: FakeOutbox::new(),
            target,
            fx,
            state: ExecutorState::new(),
        }
    }

    /// Run the executor over the first `n` items.
    fn run(&mut self, run_id: &str, n: usize, scope_complete: bool) -> RunReport {
        let evidence = atomic_evidence();
        let items = self.fx[..n].iter().map(|f| work(f, &evidence)).collect();
        Executor::new(
            &self.journal,
            &self.checkpoints,
            &self.outbox,
            &self.target,
            run_id,
        )
        .run(&mut self.state, &gate(run_id, scope_complete), items)
    }

    fn bases(&self) -> Vec<VerifiedItemBase> {
        self.fx
            .iter()
            .filter_map(|f| self.checkpoints.load_item_base(&f.item).unwrap())
            .collect()
    }

    /// Take a backup: the test builds the manifest itself from the
    /// journal bytes, the journal head and the checkpoint store.
    fn backup(&self) -> (BackupManifest, BackupChannels) {
        let bytes = self.store.snapshot();
        let bases = self.bases();
        let manifest = BackupManifest {
            schema_version: MANIFEST_SCHEMA,
            scope_id: scope_id(),
            scope_epoch: ScopeEpoch(1),
            mapping_version: MappingVersion(1),
            policy_version: PolicyVersion(1),
            journal_id: JID.to_string(),
            journal_sha256: sha256_hex(&bytes),
            journal_head: self.journal.head().unwrap(),
            journal_key_ids: BTreeSet::from([1]),
            bases: bases
                .iter()
                .map(|b| (b.logical_id.as_str().to_string(), base_digest(b)))
                .collect(),
            watermark: self.state.watermark().cloned(),
        };
        let channels = BackupChannels {
            manifest: Some(manifest.clone()),
            journal: Some(bytes),
            checkpoints: Some(bases),
        };
        (manifest, channels)
    }

    fn anchor(&self) -> &dyn AnchorPort {
        self.anchor.as_ref()
    }
}

/// A manifest rebound to `journal` bytes, so the corruption reaches
/// the replay instead of stopping at the digest check.
fn rebind(
    manifest: &BackupManifest,
    channels: &BackupChannels,
    journal: Vec<u8>,
) -> (EncryptedArtifactRef, BackupChannels) {
    let manifest = BackupManifest {
        journal_sha256: sha256_hex(&journal),
        ..manifest.clone()
    };
    let channels = BackupChannels {
        manifest: Some(manifest.clone()),
        journal: Some(journal),
        ..channels.clone()
    };
    (manifest.reference(), channels)
}

/// Split journal bytes into frames using the published header layout.
fn frames(bytes: &[u8]) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let len_at = at + FRAME_HEADER_LEN - 4;
        let mut len = [0u8; 4];
        len.copy_from_slice(&bytes[len_at..len_at + 4]);
        let end = at + FRAME_HEADER_LEN + u32::from_be_bytes(len) as usize;
        out.push(bytes[at..end].to_vec());
        at = end;
    }
    out
}

#[test]
fn anchored_restore_reconstructs_bases_watermark_operations_and_outbox() {
    let mut w = World::new(3);
    let report = w.run("run-1", 3, true);
    let watermark = match &report.status {
        RunStatus::Completed(wm) => wm.clone(),
        other => panic!("expected completed, got {other:?}"),
    };
    let (manifest, channels) = w.backup();

    let restored = restore_isolated(
        &manifest.reference(),
        &channels,
        Some(&keyring()),
        Some(w.anchor()),
        RestoreMode::Anchored,
    )
    .unwrap();

    assert_eq!(restored.status, RestoreStatus::Tested);
    assert!(restored.is_complete());
    assert_eq!(
        restored.anchor,
        AnchorStatus::Anchored {
            anchored_sequence: w.journal.head().unwrap().sequence,
            unacknowledged_tail: 0,
        }
    );
    assert_eq!(restored.manifest_digest, manifest.digest());
    // Bases: exactly the executor's committed bases.
    let committed: BTreeMap<String, VerifiedItemBase> = report
        .items
        .iter()
        .map(|(item, result)| match result {
            fleet_secrets::reconcile::executor::ItemResult::Committed(base) => {
                (item.as_str().to_string(), (**base).clone())
            }
            other => panic!("{item:?}: {other:?}"),
        })
        .collect();
    assert_eq!(restored.bases, committed);
    // The watermark is the executor's, separate from every base.
    assert_eq!(restored.watermark, Some(watermark.clone()));
    assert_eq!(w.state.watermark(), Some(&watermark));
    assert_eq!(restored.scope_id, scope_id());
    assert_eq!(restored.mapping_version, MappingVersion(1));
    assert_eq!(restored.policy_version, PolicyVersion(1));
    // Operations: every item checkpointed by run-1, none unresolved.
    for f in &w.fx {
        let op = &restored.operations[f.item.as_str()];
        assert_eq!(op.stage, OperationStage::Checkpointed);
        assert_eq!(op.run_id, "run-1");
    }
    assert!(restored.unresolved().is_empty());
    assert_eq!(
        restored.runs,
        BTreeMap::from([("run-1".to_string(), RunState::Completed)])
    );
    // Outbox: the checkpoint events the sink already holds, by ID.
    let checkpointed: BTreeSet<String> = w
        .journal
        .events()
        .unwrap()
        .iter()
        .filter(|e| e.record.kind == EventKind::ItemCheckpointed)
        .map(|e| e.record.event_id.clone())
        .collect();
    assert_eq!(restored.outbox, checkpointed);
    assert_eq!(restored.outbox, w.outbox.delivered());
    // The events are the journal's, in order.
    let journaled: Vec<EventRecord> = w
        .journal
        .events()
        .unwrap()
        .into_iter()
        .map(|e| e.record)
        .collect();
    assert_eq!(restored.events, journaled);

    // The step-1 port agrees, and binds the head and the manifest.
    let keys = keyring();
    let port = IsolatedRestore {
        channels: &channels,
        keys: Some(&keys),
        anchor: Some(w.anchor()),
        mode: RestoreMode::Anchored,
    };
    let proof = port.verify_backup_manifest(&manifest.reference()).unwrap();
    assert_eq!(proof.field_catalog_digest, manifest.digest());
    assert_eq!(
        proof.binding.revision.as_str(),
        w.journal.head().unwrap().digest
    );
    assert_eq!(
        port.restore_isolated(&manifest.reference()).unwrap(),
        watermark
    );
    // Another manifest reference is refused.
    let other = EncryptedArtifactRef::new("backup-manifest-other", "00".repeat(32));
    assert_eq!(
        port.restore(&other).unwrap_err(),
        RestoreError::ManifestMismatch
    );
}

#[test]
fn restored_backup_cannot_overwrite_newer_provider_revision() {
    let mut w = World::new(2);
    assert!(matches!(
        w.run("run-1", 2, true).status,
        RunStatus::Completed(_)
    ));
    let (manifest, channels) = w.backup();

    // After the backup, item 1 is edited outside Fleet.
    let restored_binding = w.bases()[0].target.clone();
    w.target.external_edit(
        &restored_binding.native_id,
        "password",
        present("edited-later"),
    );
    let live = w.target.item(&restored_binding.native_id).unwrap();
    let calls_before = w.target.calls().len();

    let restored = restore_isolated(
        &manifest.reference(),
        &channels,
        Some(&keyring()),
        Some(w.anchor()),
        RestoreMode::Anchored,
    )
    .unwrap();
    // Restoring touched no provider at all.
    assert_eq!(w.target.calls().len(), calls_before);

    // A fresh read shows the restored base is stale for item 1.
    let fresh = assess_fresh(&restored, &w.target);
    assert_eq!(
        fresh["item-001"],
        FreshAssessment::NewerRevision {
            restored: restored_binding.revision.clone(),
            observed: live.binding.revision.clone(),
        }
    );
    assert_eq!(fresh["item-002"], FreshAssessment::Converged);
    // Fresh assessment reads only.
    assert_eq!(w.target.update_count(), 2);

    // Writing the backed-up values back from the restored base is a
    // stale preflight: the native precondition refuses it and the
    // later edit survives.
    let mut restored_fields = live.fields.clone();
    restored_fields.insert("password".to_string(), new_value(&w.fx[0]));
    let stale = fixture(
        LogicalId::new("item-001"),
        ItemProjection {
            binding: restored_binding,
            fields: restored_fields,
        },
        "plan-restore-1",
    );
    let evidence = atomic_evidence();
    let journal = MemJournal::default();
    let outcome = Applier::new(&journal, "run-restore").apply_update(
        &mut ApplyState::new(),
        &w.target,
        UpdateInput {
            value: present("backed-up-secret"),
            ..update_input(&stale, &evidence)
        },
    );
    assert!(
        matches!(
            outcome,
            ApplyOutcome::Conflict(ApplyConflict::Revision { .. })
        ),
        "{outcome:?}"
    );
    assert_eq!(w.target.update_count(), 2);
    assert_eq!(
        w.target.item(&live.binding.native_id).unwrap(),
        live,
        "the later edit must survive"
    );

    // Unreadable provider: unknown, never absence or deletion.
    w.target.set_deny_reads(true);
    let fresh = assess_fresh(&restored, &w.target);
    assert!(fresh.values().all(|v| *v == FreshAssessment::Unavailable));
}

#[test]
fn missing_key_or_anchor_cannot_report_restore_complete() {
    let mut w = World::new(2);
    w.run("run-1", 2, true);
    let (manifest, channels) = w.backup();
    let reference = manifest.reference();
    let restore = |keys: Option<&Keyring>, anchor: Option<&dyn AnchorPort>, mode| {
        restore_isolated(&reference, &channels, keys, anchor, mode)
    };

    // No recovery keys, or keys without the backup's key ID.
    assert_eq!(
        restore(None, Some(w.anchor()), RestoreMode::Anchored).unwrap_err(),
        RestoreError::KeyUnavailable(1)
    );
    let wrong = Keyring::new(JournalKey::new(2, [9u8; 32]));
    assert_eq!(
        restore(Some(&wrong), Some(w.anchor()), RestoreMode::Anchored).unwrap_err(),
        RestoreError::KeyUnavailable(1)
    );
    // Anchored restore without an anchor, with an anchor that never
    // acknowledged this journal, or with the anchor down.
    assert_eq!(
        restore(Some(&keyring()), None, RestoreMode::Anchored).unwrap_err(),
        RestoreError::AnchorRequired
    );
    let blank = MemAnchor::new();
    assert_eq!(
        restore(Some(&keyring()), Some(&blank), RestoreMode::Anchored).unwrap_err(),
        RestoreError::AnchorRequired
    );
    w.anchor.set_unavailable(true);
    assert_eq!(
        restore(Some(&keyring()), Some(w.anchor()), RestoreMode::Anchored).unwrap_err(),
        RestoreError::AnchorUnavailable
    );
    w.anchor.set_unavailable(false);

    // Explicitly unanchored local replay: limited, never complete.
    let limited = restore(Some(&keyring()), None, RestoreMode::UnanchoredLocal).unwrap();
    assert_eq!(limited.status, RestoreStatus::LimitedConsistency);
    assert_eq!(limited.anchor, AnchorStatus::TailRollbackUnproven);
    assert!(!limited.is_complete());
    let keys = keyring();
    let port = IsolatedRestore {
        channels: &channels,
        keys: Some(&keys),
        anchor: None,
        mode: RestoreMode::UnanchoredLocal,
    };
    assert!(port.verify_backup_manifest(&reference).is_err());
    assert!(port.restore_isolated(&reference).is_err());

    // A missing channel is never treated as empty.
    for (channels, missing) in [
        (
            BackupChannels {
                manifest: None,
                ..channels.clone()
            },
            Channel::Manifest,
        ),
        (
            BackupChannels {
                journal: None,
                ..channels.clone()
            },
            Channel::Journal,
        ),
        (
            BackupChannels {
                checkpoints: None,
                ..channels.clone()
            },
            Channel::Checkpoints,
        ),
    ] {
        assert_eq!(
            restore_isolated(
                &reference,
                &channels,
                Some(&keyring()),
                Some(w.anchor()),
                RestoreMode::Anchored
            )
            .unwrap_err(),
            RestoreError::ChannelMissing(missing)
        );
    }

    // The full restore succeeds once everything is present.
    assert!(
        restore(Some(&keyring()), Some(w.anchor()), RestoreMode::Anchored)
            .unwrap()
            .is_complete()
    );
}

#[test]
fn old_backup_after_anchored_progress_is_rollback() {
    let mut w = World::new(3);
    w.run("run-1", 2, false);
    let (old_manifest, old_channels) = w.backup();
    // The live journal moves on and the anchor acknowledges it.
    w.run("run-2", 3, true);
    let anchored = w.anchor.latest(JID).unwrap().unwrap();
    assert!(anchored.sequence > old_manifest.journal_head.sequence);

    // The old backup is a valid prefix, but the anchor proves it is
    // rolled back: it cannot be reported complete.
    assert_eq!(
        restore_isolated(
            &old_manifest.reference(),
            &old_channels,
            Some(&keyring()),
            Some(w.anchor()),
            RestoreMode::Anchored,
        )
        .unwrap_err(),
        RestoreError::RollbackDetected {
            anchored: anchored.sequence,
            present: old_manifest.journal_head.sequence,
        }
    );
    // Without the anchor the same prefix replays, labeled unproven.
    let limited = restore_isolated(
        &old_manifest.reference(),
        &old_channels,
        Some(&keyring()),
        None,
        RestoreMode::UnanchoredLocal,
    )
    .unwrap();
    assert_eq!(limited.status, RestoreStatus::LimitedConsistency);
    assert!(limited.watermark.is_none());

    // An anchor whose head digest disagrees with the journal.
    let forked = MemAnchor::new();
    forked
        .acknowledge(&TailHead {
            journal_id: JID.to_string(),
            sequence: 2,
            digest: "ff".repeat(32),
        })
        .unwrap();
    assert_eq!(
        restore_isolated(
            &old_manifest.reference(),
            &old_channels,
            Some(&keyring()),
            Some(&forked),
            RestoreMode::Anchored,
        )
        .unwrap_err(),
        RestoreError::AnchorMismatch { sequence: 2 }
    );
}

#[test]
fn corrupt_torn_reordered_or_conflicting_journal_fails_closed() {
    let mut w = World::new(2);
    w.run("run-1", 2, true);
    let (manifest, channels) = w.backup();
    let bytes = channels.journal.clone().unwrap();
    let restore = |reference: &EncryptedArtifactRef, channels: &BackupChannels| {
        restore_isolated(
            reference,
            channels,
            Some(&keyring()),
            None,
            RestoreMode::UnanchoredLocal,
        )
    };

    // Tampered bytes the manifest does not cover.
    let mut tampered = bytes.clone();
    // A ciphertext byte of the first frame.
    tampered[FRAME_HEADER_LEN + 2] ^= 0x01;
    let bad = BackupChannels {
        journal: Some(tampered.clone()),
        ..channels.clone()
    };
    assert_eq!(
        restore(&manifest.reference(), &bad).unwrap_err(),
        RestoreError::ArtifactTampered(Channel::Journal)
    );
    // The same tamper with a rebound manifest fails authentication.
    let (reference, rebound) = rebind(&manifest, &channels, tampered);
    assert!(matches!(
        restore(&reference, &rebound).unwrap_err(),
        RestoreError::Journal(_)
    ));

    // A torn final frame.
    let torn = bytes[..bytes.len() - 5].to_vec();
    let (reference, rebound) = rebind(&manifest, &channels, torn);
    assert!(matches!(
        restore(&reference, &rebound).unwrap_err(),
        RestoreError::Journal(JournalError::TornTail { .. })
    ));

    // Two frames swapped.
    let mut parts = frames(&bytes);
    assert_eq!(parts.len() as u64, manifest.journal_head.sequence);
    parts.swap(1, 2);
    let (reference, rebound) = rebind(&manifest, &channels, parts.concat());
    assert!(matches!(
        restore(&reference, &rebound).unwrap_err(),
        RestoreError::Journal(_)
    ));

    // A whole valid frame dropped from the interior.
    let mut parts = frames(&bytes);
    parts.remove(2);
    let (reference, rebound) = rebind(&manifest, &channels, parts.concat());
    assert!(matches!(
        restore(&reference, &rebound).unwrap_err(),
        RestoreError::Journal(_)
    ));

    // A correctly chained journal that reuses one event ID for two
    // different events.
    let key = JournalKey::new(1, [3u8; 32]);
    let mut previous = GENESIS_DIGEST.to_string();
    let mut forged = Vec::new();
    for (sequence, kind) in [(1u64, EventKind::RunCreated), (2, EventKind::RunCompleted)] {
        let mut meta = EventMeta::default();
        if !kind.is_observational() {
            meta.plan_digest = Some(synthetic_plan_digest("run-1"));
        }
        let record = EventRecord {
            event_id: "evt-dup".to_string(),
            run_id: "run-1".to_string(),
            kind,
            item: None,
            meta,
        };
        let digest = event_digest(JID, sequence, &previous, &record);
        let mut plaintext =
            canonical_envelope(JID, sequence, &previous, &record, Some(&digest)).into_bytes();
        plaintext.push(b'\n');
        let mut nonce = [0u8; 12];
        nonce[0] = sequence as u8;
        forged.extend(seal_frame(JID, &key, sequence, nonce, &plaintext).unwrap());
        previous = digest;
    }
    let forged_manifest = BackupManifest {
        journal_head: TailHead {
            journal_id: JID.to_string(),
            sequence: 2,
            digest: previous,
        },
        bases: BTreeMap::new(),
        watermark: None,
        ..manifest.clone()
    };
    let forged_channels = BackupChannels {
        checkpoints: Some(Vec::new()),
        ..channels.clone()
    };
    let (reference, rebound) = rebind(&forged_manifest, &forged_channels, forged);
    assert_eq!(
        restore(&reference, &rebound).unwrap_err(),
        RestoreError::Journal(JournalError::DuplicateEventId)
    );

    // An unsupported manifest schema.
    let future = BackupManifest {
        schema_version: MANIFEST_SCHEMA + 1,
        ..manifest.clone()
    };
    let future_channels = BackupChannels {
        manifest: Some(future.clone()),
        ..channels.clone()
    };
    assert_eq!(
        restore(&future.reference(), &future_channels).unwrap_err(),
        RestoreError::UnsupportedSchema(MANIFEST_SCHEMA + 1)
    );
}

#[test]
fn checkpoints_must_match_manifest_and_durable_events() {
    let mut w = World::new(2);
    w.run("run-1", 2, true);
    let (manifest, channels) = w.backup();
    let restore = |manifest: &BackupManifest, channels: &BackupChannels| {
        let channels = BackupChannels {
            manifest: Some(manifest.clone()),
            ..channels.clone()
        };
        restore_isolated(
            &manifest.reference(),
            &channels,
            Some(&keyring()),
            Some(w.anchor()),
            RestoreMode::Anchored,
        )
    };
    let bases = channels.checkpoints.clone().unwrap();

    // A delivered base that differs from its manifest digest.
    let mut altered = bases.clone();
    altered[0].target = NativeBinding::new(
        altered[0].target.native_id.clone(),
        fleet_secrets::reconcile::contract::Revision::new("rev-forged"),
    );
    let bad = BackupChannels {
        checkpoints: Some(altered),
        ..channels.clone()
    };
    assert_eq!(
        restore(&manifest, &bad).unwrap_err(),
        RestoreError::CheckpointMismatch("item-001".to_string())
    );

    // A manifest base that was not delivered.
    let short = BackupChannels {
        checkpoints: Some(bases[1..].to_vec()),
        ..channels.clone()
    };
    assert_eq!(
        restore(&manifest, &short).unwrap_err(),
        RestoreError::CheckpointMissing("item-001".to_string())
    );

    // A base, bound by the manifest, with no durable checkpoint
    // event behind it (an orphan is never authority).
    let mut orphan = bases[0].clone();
    orphan.logical_id = LogicalId::new("item-999");
    let mut with_orphan = manifest.clone();
    with_orphan
        .bases
        .insert("item-999".to_string(), base_digest(&orphan));
    let mut delivered = bases.clone();
    delivered.push(orphan);
    let orphaned = BackupChannels {
        checkpoints: Some(delivered),
        ..channels.clone()
    };
    assert_eq!(
        restore(&with_orphan, &orphaned).unwrap_err(),
        RestoreError::CheckpointUnreferenced("item-999".to_string())
    );

    // A base resting on events after its own checkpoint.
    let mut late = bases[0].clone();
    late.event_prefix_len = manifest.journal_head.sequence;
    let mut late_manifest = manifest.clone();
    late_manifest
        .bases
        .insert("item-001".to_string(), base_digest(&late));
    let late_channels = BackupChannels {
        checkpoints: Some(vec![late, bases[1].clone()]),
        ..channels.clone()
    };
    assert_eq!(
        restore(&late_manifest, &late_channels).unwrap_err(),
        RestoreError::CheckpointUnreferenced("item-001".to_string())
    );

    // A watermark for another epoch, or resting on no completion.
    let mut wrong_epoch = manifest.clone();
    if let Some(wm) = wrong_epoch.watermark.as_mut() {
        wm.scope_epoch = ScopeEpoch(2);
    }
    assert_eq!(
        restore(&wrong_epoch, &channels).unwrap_err(),
        RestoreError::WatermarkMismatch
    );
    let mut early = manifest.clone();
    if let Some(wm) = early.watermark.as_mut() {
        wm.complete_event_prefix_len = 1;
    }
    assert_eq!(
        restore(&early, &channels).unwrap_err(),
        RestoreError::WatermarkMismatch
    );

    // The manifest head must be the journal's head.
    let mut wrong_head = manifest.clone();
    wrong_head.journal_head.sequence -= 1;
    assert_eq!(
        restore(&wrong_head, &channels).unwrap_err(),
        RestoreError::HeadMismatch
    );

    assert!(restore(&manifest, &channels).unwrap().is_complete());
}

#[test]
fn terminal_run_replay_appends_new_run() {
    let mut w = World::new(3);
    // run-1 commits items 1 and 2. run-2 adds item 3, whose provider
    // accepts the write but whose readback is denied: run-2 ends
    // with item 3 unresolved.
    assert_eq!(w.run("run-1", 2, false).committed(), 2);
    w.target.deny_reads_after_next_update();
    let report = w.run("run-2", 3, true);
    assert_eq!(report.status, RunStatus::Partial);
    assert!(matches!(
        report.items[2].1,
        fleet_secrets::reconcile::executor::ItemResult::Uncommitted(
            ApplyOutcome::AcceptedUnverified { .. }
        )
    ));
    let (manifest, channels) = w.backup();
    let restored = restore_isolated(
        &manifest.reference(),
        &channels,
        Some(&keyring()),
        Some(w.anchor()),
        RestoreMode::Anchored,
    )
    .unwrap();
    assert!(restored.is_complete());
    assert_eq!(
        restored.unresolved(),
        BTreeSet::from(["item-003".to_string()])
    );
    assert_eq!(
        restored.operations["item-003"].stage,
        OperationStage::Accepted
    );
    assert_eq!(restored.runs["run-2"], RunState::Open);

    let bytes_before = w.store.snapshot();
    let events_before = w.journal.events().unwrap();
    let replay = begin_replay_run(&w.journal, &restored, "run-2", "run-3").unwrap();
    assert_eq!(replay.run_id, "run-3");
    assert_eq!(replay.replay_of, "run-2");
    assert_eq!(replay.event_id, "rp-run-3.of.run-2");
    assert_eq!(
        replay.pending_items,
        BTreeSet::from(["item-003".to_string()])
    );

    // Append-only: the old bytes and events are untouched, and one
    // new run event follows them.
    let bytes_after = w.store.snapshot();
    assert!(bytes_after.starts_with(&bytes_before));
    let events_after = w.journal.events().unwrap();
    assert_eq!(events_after.len(), events_before.len() + 1);
    assert_eq!(&events_after[..events_before.len()], &events_before[..]);
    let added = &events_after.last().unwrap().record;
    assert_eq!(added.kind, EventKind::RunCreated);
    assert_eq!(added.run_id, "run-3");
    assert_eq!(added.event_id, "rp-run-3.of.run-2");
    assert!(
        events_after[..events_before.len()]
            .iter()
            .all(|e| e.record.run_id != "run-3")
    );

    // Refusals: unknown run, a reused run ID, a repeat of the same
    // replay, and a restore that is only limited.
    assert_eq!(
        begin_replay_run(&w.journal, &restored, "run-9", "run-4").unwrap_err(),
        ReplayError::UnknownRun
    );
    assert_eq!(
        begin_replay_run(&w.journal, &restored, "run-2", "run-1").unwrap_err(),
        ReplayError::InvalidRunId
    );
    assert_eq!(
        begin_replay_run(&w.journal, &restored, "run-2", "run-3").unwrap_err(),
        ReplayError::JournalFailed
    );
    assert_eq!(w.journal.events().unwrap().len(), events_after.len());
    let limited = restore_isolated(
        &manifest.reference(),
        &channels,
        Some(&keyring()),
        None,
        RestoreMode::UnanchoredLocal,
    )
    .unwrap();
    assert_eq!(
        begin_replay_run(&w.journal, &limited, "run-2", "run-5").unwrap_err(),
        ReplayError::RestoreIncomplete
    );
    // A completed run replays too, with nothing pending.
    let mut done = World::new(1);
    done.run("run-1", 1, true);
    let (m, c) = done.backup();
    let restored = restore_isolated(
        &m.reference(),
        &c,
        Some(&keyring()),
        Some(done.anchor()),
        RestoreMode::Anchored,
    )
    .unwrap();
    assert_eq!(restored.runs["run-1"], RunState::Completed);
    let replay = begin_replay_run(&done.journal, &restored, "run-1", "run-2").unwrap();
    assert!(replay.pending_items.is_empty());
}

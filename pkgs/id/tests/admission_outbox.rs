//! ABI.md boundary audit (Run 252, `2027-01-01T17:28:07Z` / `2027-01-01T11:28:07-0600`).
//!
//! This Rust integration test exercises the durable outbox journal adapter
//! purely on the native host side and does not export or call any Wasm32 guest
//! symbols (`plaza_*` in `pkgs/id/examples/roc-world/ABI.md` or `web_*` in
//! `pkgs/id/examples/roc-web-wasm/ABI.md`), nor the 3-callback native stdio ABI
//! (`roc_init`, `roc_update`, `roc_view` in `pkgs/id/examples/roc-stdio/platform.roc`).
//!
//! Audit result: no ABI signature, layout, ownership, or error-code drift found.

//! Durable outbox journal adapter (issue #17179, slice 3):
//! the admission pipeline judged against an outbox journal
//! that lives in an append-only file, not in memory.
//!
//! Oracle: **model** — the #10192 oracle extended per #17179:
//! post-commit delivery is at least once and deduped by stable
//! event ID, and those invariants hold across a process restart
//! with the durable adapters. Concretely, against
//! [`FileOutboxJournal`]:
//!
//! - A delivery that failed before the restart is still pending
//!   after it; `retry_outbox` on the restarted pipeline delivers
//!   it and clears it, and the cleared delivery does not
//!   resurrect on a further restart.
//! - A retry that keeps failing updates the one pending record
//!   for its (event ID, hook ID) — attempts accumulate on the
//!   same record, never a duplicate delivery record.
//! - The journal round-trips directly: pending snapshots fold
//!   in stable (event ID, hook ID) order, clears remove exactly
//!   their key, and a corrupt record halts (fail-closed) rather
//!   than guessing at delivery state.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, FileOutboxJournal, HookId, MemoryOperationLedger, OperationId, OutboxEvent,
    OutboxHook, OutboxJournal, PipelineOutcome, Reauthorizer,
};
use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};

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

struct AlwaysOk;

impl Reauthorizer for AlwaysOk {
    fn policy_epoch(&self) -> u64 {
        7
    }

    fn reauthorize(
        &self,
        _receipt: &AdmissionReceipt,
        _context: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        Ok(())
    }
}

fn outbox_dir(tag: &str) -> PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "id-admission-outbox-it-{}-{tag}-{n}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// An outbox hook whose failure mode the test flips, recording
/// every event ID it accepted.
struct FlakyHook {
    id: HookId,
    failing: Mutex<bool>,
    delivered: Arc<Mutex<Vec<String>>>,
}

impl FlakyHook {
    fn new(id: &str, failing: bool) -> (Self, Arc<Mutex<Vec<String>>>) {
        let delivered = Arc::new(Mutex::new(Vec::new()));
        (
            Self {
                id: HookId::new(id).unwrap(),
                failing: Mutex::new(failing),
                delivered: delivered.clone(),
            },
            delivered,
        )
    }
}

impl OutboxHook for FlakyHook {
    fn id(&self) -> &HookId {
        &self.id
    }

    fn deliver(&self, event: &OutboxEvent) -> Result<(), String> {
        if *self.failing.lock().unwrap() {
            return Err("receiver unavailable".to_string());
        }
        self.delivered.lock().unwrap().push(event.event_id.clone());
        Ok(())
    }
}

fn pipeline(journal_path: PathBuf, hook: FlakyHook) -> AdmissionPipeline {
    let mut pipeline = AdmissionPipeline::new(
        gate(),
        Arc::new(AlwaysOk),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(FileOutboxJournal::new(journal_path)),
    );
    pipeline.register_outbox(Arc::new(hook));
    pipeline
}

#[test]
fn failed_delivery_survives_restart_and_clears_on_retry() {
    let dir = outbox_dir("retry");
    let journal_path = dir.join("admission-outbox");

    // First "process": the commit lands, the delivery fails and
    // is recorded pending.
    let (hook, delivered) = FlakyHook::new("notify", true);
    let first = pipeline(journal_path.clone(), hook);
    let outcome = first
        .run(
            OperationId::new("op-1").unwrap(),
            &envelope(vec![1; 8]),
            &context(),
            |_input| Ok(()),
        )
        .unwrap();
    match outcome {
        PipelineOutcome::Committed { pending_outbox, .. } => {
            assert_eq!(pending_outbox.len(), 1);
        }
        other => panic!("expected Committed with one pending delivery, got {other:?}"),
    }
    assert!(delivered.lock().unwrap().is_empty());
    drop(first);

    // Restart: the pending delivery is still there, with its
    // first failure recorded.
    let journal = FileOutboxJournal::new(journal_path.clone());
    let pending = journal.pending().unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].hook_id.as_str(), "notify");
    assert_eq!(pending[0].attempts, 1);
    assert_eq!(pending[0].last_error, "receiver unavailable");
    let event_id = pending[0].event_id.clone();
    drop(journal);

    // Restarted pipeline, healthy hook: the retry delivers the
    // same stable event ID and clears the record.
    let (hook, delivered) = FlakyHook::new("notify", false);
    let second = pipeline(journal_path.clone(), hook);
    let still_pending = second.retry_outbox().unwrap();
    assert!(still_pending.is_empty());
    assert_eq!(delivered.lock().unwrap().as_slice(), [event_id]);
    drop(second);

    // A further restart sees an empty journal: the tombstone
    // holds, the cleared delivery does not resurrect.
    let journal = FileOutboxJournal::new(journal_path);
    assert!(journal.pending().unwrap().is_empty());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn failing_retry_updates_the_same_pending_record_across_restart() {
    let dir = outbox_dir("dedupe");
    let journal_path = dir.join("admission-outbox");

    let (hook, _delivered) = FlakyHook::new("notify", true);
    let first = pipeline(journal_path.clone(), hook);
    first
        .run(
            OperationId::new("op-1").unwrap(),
            &envelope(vec![1; 8]),
            &context(),
            |_input| Ok(()),
        )
        .unwrap();
    // One retry in the first process: attempts go to 2 on the
    // same record.
    assert_eq!(first.retry_outbox().unwrap().len(), 1);
    drop(first);

    // Restart and retry again: still exactly one pending record
    // for the (event, hook) pair — replay dedupes, it does not
    // accumulate duplicate delivery records — with attempts at 3.
    let (hook, _delivered) = FlakyHook::new("notify", true);
    let second = pipeline(journal_path.clone(), hook);
    assert_eq!(second.retry_outbox().unwrap().len(), 1);
    drop(second);

    let journal = FileOutboxJournal::new(journal_path);
    let pending = journal.pending().unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].attempts, 3);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn journal_fold_orders_stably_and_clear_removes_only_its_key() {
    let dir = outbox_dir("fold");
    let journal_path = dir.join("admission-outbox");

    // Two committed operations against failing hooks give two
    // real pending records with distinct stable event IDs.
    let (hook, _delivered) = FlakyHook::new("notify", true);
    let first = pipeline(journal_path.clone(), hook);
    for op in ["op-a", "op-b"] {
        first
            .run(
                OperationId::new(op).unwrap(),
                &envelope(op.as_bytes().to_vec()),
                &context(),
                |_input| Ok(()),
            )
            .unwrap();
    }
    drop(first);

    let journal = FileOutboxJournal::new(journal_path.clone());
    let pending = journal.pending().unwrap();
    assert_eq!(pending.len(), 2);
    let mut ids: Vec<&str> = pending.iter().map(|p| p.event_id.as_str()).collect();
    let sorted = {
        let mut v = ids.clone();
        v.sort_unstable();
        v
    };
    assert_eq!(ids, sorted, "pending() folds in stable event ID order");
    ids.clear();

    // Clearing one key removes exactly that record, durably.
    let cleared = pending[0].clone();
    journal.clear(&cleared.event_id, &cleared.hook_id);
    drop(journal);

    let journal = FileOutboxJournal::new(journal_path);
    let remaining = journal.pending().unwrap();
    assert_eq!(remaining.len(), 1);
    assert_ne!(remaining[0].event_id, cleared.event_id);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn corrupt_outbox_record_fails_closed_with_an_error() {
    // Issue #20568: the read path surfaces corruption as a
    // typed error instead of halting the process, and the
    // corrupt bytes stay on disk for operator repair.
    let dir = outbox_dir("corrupt");
    let journal_path = dir.join("admission-outbox");
    std::fs::write(&journal_path, "adm-outbox-v1 kind=pending evid=zz\n").unwrap();
    let journal = FileOutboxJournal::new(journal_path.clone());
    let error = journal.pending().unwrap_err();
    assert!(error.contains("corrupt"), "unexpected error: {error}");
    assert_eq!(
        std::fs::read(&journal_path).unwrap(),
        b"adm-outbox-v1 kind=pending evid=zz\n"
    );
}

//! Durable operation ledger adapter (issue #17179, slice 2):
//! the admission pipeline judged against an operation ledger
//! that lives in an append-only file, not in memory.
//!
//! Oracle: **model** — the #10192 oracle extended per #17179:
//! the same invariants hold across a process restart with the
//! durable adapters. Concretely, against
//! [`FileOperationLedger`]:
//!
//! - An operation committed before the restart resolves as
//!   `AlreadyCommitted` after it — the commit step does not run
//!   again (replay does not double-apply), and the readback
//!   receipt is the original admission's receipt.
//! - Re-presenting the committed operation's ID with a different
//!   envelope after the restart is a replay rejection.
//! - An operation left `Admitted` by a failed commit resumes
//!   after the restart at its recorded prepare cursor: completed
//!   hooks do not re-run, and their annotations reach the commit
//!   step.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, Annotation, FileOperationLedger, HookId, LifecycleRejection,
    MemoryOutboxJournal, OpState, OperationId, OperationLedger, PipelineOutcome, PrepareDecision,
    PrepareHook, PrepareInput, Reauthorizer,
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

fn ledger_dir(tag: &str) -> PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "id-admission-ledger-it-{}-{tag}-{n}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

struct Rig {
    pipeline: AdmissionPipeline,
    ledger: Arc<FileOperationLedger>,
    commits: Arc<Mutex<Vec<String>>>,
}

fn rig(ledger_path: PathBuf) -> Rig {
    let ledger = Arc::new(FileOperationLedger::new(ledger_path));
    let pipeline = AdmissionPipeline::new(
        gate(),
        Arc::new(AlwaysOk),
        ledger.clone(),
        Arc::new(MemoryOutboxJournal::new()),
    );
    Rig {
        pipeline,
        ledger,
        commits: Arc::new(Mutex::new(Vec::new())),
    }
}

impl Rig {
    fn run(
        &self,
        operation_id: &str,
        payload: Vec<u8>,
    ) -> Result<PipelineOutcome, LifecycleRejection> {
        let commits = self.commits.clone();
        self.pipeline.run(
            OperationId::new(operation_id).unwrap(),
            &envelope(payload),
            &context(),
            move |input| {
                commits
                    .lock()
                    .unwrap()
                    .push(input.operation_id.as_str().to_string());
                Ok(())
            },
        )
    }
}

#[test]
fn committed_operation_replays_as_already_committed_after_restart() {
    let dir = ledger_dir("replay");
    let ledger_path = dir.join("admission-ledger");

    // First "process": the operation commits.
    let first = rig(ledger_path.clone());
    let first_receipt = match first.run("op-1", vec![1; 8]).unwrap() {
        PipelineOutcome::Committed { receipt, .. } => receipt,
        other => panic!("expected Committed, got {other:?}"),
    };
    assert_eq!(first.commits.lock().unwrap().len(), 1);
    drop(first);

    // Restart: a fresh pipeline over the same log resolves the
    // re-presented operation by readback — no second commit.
    let second = rig(ledger_path.clone());
    match second.run("op-1", vec![1; 8]).unwrap() {
        PipelineOutcome::AlreadyCommitted { receipt } => {
            assert_eq!(receipt, first_receipt);
        }
        other => panic!("expected AlreadyCommitted after restart, got {other:?}"),
    }
    assert!(
        second.commits.lock().unwrap().is_empty(),
        "replay must not re-run the commit step"
    );
    let entry = second
        .ledger
        .entry(&OperationId::new("op-1").unwrap())
        .expect("ledger entry recorded");
    assert_eq!(entry.state, OpState::Committed);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn different_envelope_under_committed_operation_is_replay_rejected_after_restart() {
    let dir = ledger_dir("replay-binding");
    let ledger_path = dir.join("admission-ledger");

    let first = rig(ledger_path.clone());
    match first.run("op-1", vec![1; 8]).unwrap() {
        PipelineOutcome::Committed { .. } => {}
        other => panic!("expected Committed, got {other:?}"),
    }
    drop(first);

    // Restart: the operation ID is still bound to the first
    // envelope; a different envelope under the same ID is a
    // replay rejection, never a fresh admission.
    let second = rig(ledger_path);
    match second.run("op-1", vec![2; 8]) {
        Err(LifecycleRejection::Replay { .. }) => {}
        other => panic!("expected Replay rejection after restart, got {other:?}"),
    }
    assert!(second.commits.lock().unwrap().is_empty());

    let _ = std::fs::remove_dir_all(&dir);
}

/// A prepare hook that counts its runs and annotates once.
struct CountingHook {
    id: HookId,
    runs: Arc<AtomicUsize>,
}

impl PrepareHook for CountingHook {
    fn id(&self) -> &HookId {
        &self.id
    }

    fn namespace(&self) -> &str {
        "counter"
    }

    fn prepare(&self, _input: &PrepareInput<'_>) -> PrepareDecision {
        self.runs.fetch_add(1, Ordering::Relaxed);
        PrepareDecision::Annotate(vec![
            Annotation::new("counter", "ran", b"once".to_vec()).unwrap(),
        ])
    }
}

#[test]
fn admitted_operation_resumes_prepare_cursor_after_restart() {
    let dir = ledger_dir("resume");
    let ledger_path = dir.join("admission-ledger");
    let operation_id = OperationId::new("op-resume").unwrap();

    // First "process": the hook runs, then the commit step
    // fails — the entry rests Admitted, resumable.
    let first_runs = Arc::new(AtomicUsize::new(0));
    let first = {
        let mut rig = rig(ledger_path.clone());
        rig.pipeline.register_prepare(Arc::new(CountingHook {
            id: HookId::new("counter").unwrap(),
            runs: first_runs.clone(),
        }));
        rig
    };
    let failed = first.pipeline.run(
        operation_id.clone(),
        &envelope(vec![3; 8]),
        &context(),
        |_input| Err("store unavailable".to_string()),
    );
    match failed {
        Err(LifecycleRejection::CommitFailed { .. }) => {}
        other => panic!("expected CommitFailed, got {other:?}"),
    }
    assert_eq!(first_runs.load(Ordering::Relaxed), 1);
    let resting = first
        .ledger
        .entry(&operation_id)
        .expect("entry recorded by the failed run");
    assert_eq!(resting.state, OpState::Admitted);
    assert_eq!(resting.prepare_cursor, 1);
    drop(first);

    // Restart: the resumed run does not re-run the completed
    // hook (its cursor survived), the hook's annotation reaches
    // the commit step, and the operation commits.
    let second_runs = Arc::new(AtomicUsize::new(0));
    let second = {
        let mut rig = rig(ledger_path.clone());
        rig.pipeline.register_prepare(Arc::new(CountingHook {
            id: HookId::new("counter").unwrap(),
            runs: second_runs.clone(),
        }));
        rig
    };
    let committed_annotations = Arc::new(Mutex::new(Vec::new()));
    let seen = committed_annotations.clone();
    let outcome = second
        .pipeline
        .run(
            operation_id.clone(),
            &envelope(vec![3; 8]),
            &context(),
            move |input| {
                seen.lock()
                    .unwrap()
                    .extend(input.annotations.iter().cloned());
                Ok(())
            },
        )
        .unwrap();
    match outcome {
        PipelineOutcome::Committed { .. } => {}
        other => panic!("expected Committed after resume, got {other:?}"),
    }
    assert_eq!(
        second_runs.load(Ordering::Relaxed),
        0,
        "a resumed operation continues at its recorded prepare cursor"
    );
    let seen = committed_annotations.lock().unwrap();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].namespace(), "counter");
    assert_eq!(seen[0].value(), b"once");
    drop(seen);
    let entry = second
        .ledger
        .entry(&operation_id)
        .expect("entry recorded after resume");
    assert_eq!(entry.state, OpState::Committed);

    let _ = std::fs::remove_dir_all(&dir);
}

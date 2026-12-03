//! Durable policy-epoch adapter (issue #17179, slice 1): the
//! admission pipeline judged against a policy epoch that lives in
//! a file, not in a test double.
//!
//! Oracle: **model** — the #10192 oracle extended per #17179: the
//! same invariants hold across a process restart with the durable
//! adapters. Concretely, against [`FilePolicyEpochSource`]:
//!
//! - A commit judged at a stamped epoch records exactly that
//!   epoch in its outcome.
//! - Dropping the pipeline and the source and rebuilding both over
//!   the same record (the restart case) still commits, at the same
//!   epoch — state survives, nothing is replayed or reset.
//! - A missing or corrupt epoch record refuses the commit at the
//!   reauthorization stage (fail-closed): the commit step never
//!   runs and the ledger entry rests `Rejected`, never `Committed`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, DurableEpochReauthorizer, FilePolicyEpochSource, LifecycleRejection,
    MemoryOperationLedger, MemoryOutboxJournal, OpState, OperationId, OperationLedger,
    PipelineOutcome, PolicyEpochSource, Reauthorizer,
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

/// The production policy judgment this slice does not replace:
/// always satisfied, so the only variable under test is the
/// durable epoch the judgment is bound to.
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

fn epoch_dir(tag: &str) -> PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "id-admission-epoch-it-{}-{tag}-{n}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

struct Rig {
    pipeline: AdmissionPipeline,
    ledger: Arc<MemoryOperationLedger>,
    commits: Arc<Mutex<Vec<String>>>,
}

fn rig(epoch_path: PathBuf) -> Rig {
    let ledger = Arc::new(MemoryOperationLedger::new());
    let reauthorizer = Arc::new(DurableEpochReauthorizer::new(
        FilePolicyEpochSource::new(epoch_path),
        AlwaysOk,
    ));
    let pipeline = AdmissionPipeline::new(
        gate(),
        reauthorizer,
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
    fn run(&self, operation_id: &str) -> Result<PipelineOutcome, LifecycleRejection> {
        let commits = self.commits.clone();
        self.pipeline.run(
            OperationId::new(operation_id).unwrap(),
            &envelope(vec![1; 8]),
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
fn commits_record_the_durable_epoch_and_it_survives_restart() {
    let dir = epoch_dir("restart");
    let epoch_path = dir.join("policy-epoch");
    let source = FilePolicyEpochSource::new(&epoch_path);
    assert_eq!(source.advance_to(7), Ok(7));
    drop(source);

    // First "process": commits at the stamped epoch.
    let first = rig(epoch_path.clone());
    match first.run("op-1").unwrap() {
        PipelineOutcome::Committed { policy_epoch, .. } => assert_eq!(policy_epoch, 7),
        other => panic!("expected Committed, got {other:?}"),
    }
    assert_eq!(first.commits.lock().unwrap().len(), 1);
    drop(first);

    // Restart: a fresh pipeline over the same record sees the
    // same epoch — never a reset to a default.
    let second = rig(epoch_path.clone());
    match second.run("op-2").unwrap() {
        PipelineOutcome::Committed { policy_epoch, .. } => assert_eq!(policy_epoch, 7),
        other => panic!("expected Committed after restart, got {other:?}"),
    }

    // Advancing the epoch is what the next commit is judged at.
    let source = FilePolicyEpochSource::new(&epoch_path);
    assert_eq!(source.advance_to(8), Ok(8));
    drop(source);
    let third = rig(epoch_path.clone());
    match third.run("op-3").unwrap() {
        PipelineOutcome::Committed { policy_epoch, .. } => assert_eq!(policy_epoch, 8),
        other => panic!("expected Committed at epoch 8, got {other:?}"),
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn missing_epoch_record_blocks_commit_fail_closed() {
    let dir = epoch_dir("missing");
    let rig = rig(dir.join("policy-epoch"));
    let outcome = rig.run("op-missing");
    match outcome {
        Err(LifecycleRejection::Reauthorization(AdmissionRejection::Policy { problem })) => {
            assert!(problem.contains("fail-closed"), "{problem}");
        }
        other => panic!("expected fail-closed reauthorization refusal, got {other:?}"),
    }
    assert!(rig.commits.lock().unwrap().is_empty());
    let entry = rig
        .ledger
        .entry(&OperationId::new("op-missing").unwrap())
        .expect("ledger entry recorded");
    assert_eq!(entry.state, OpState::Rejected);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn corrupt_epoch_record_blocks_commit_fail_closed() {
    let dir = epoch_dir("corrupt");
    let epoch_path = dir.join("policy-epoch");
    std::fs::write(&epoch_path, "epoch-seven\n").unwrap();
    let rig = rig(epoch_path);
    let outcome = rig.run("op-corrupt");
    match outcome {
        Err(LifecycleRejection::Reauthorization(AdmissionRejection::Policy { problem })) => {
            assert!(problem.contains("fail-closed"), "{problem}");
        }
        other => panic!("expected fail-closed reauthorization refusal, got {other:?}"),
    }
    assert!(rig.commits.lock().unwrap().is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

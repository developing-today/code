//! Spec-derived test table (#20793, batch 2): deterministic `OperationLedger`
//! state transitions on fixed inputs for `MemoryOperationLedger` and
//! `FileOperationLedger` parity, plus `FileOperationLedger` fail-closed
//! corruption cases.
//!
//! Contract source: `pkgs/id/crates/id-store/src/admission.rs`
//! - `OpState` (`Admitted`, `Committed`, `Rejected`) & `LedgerEntry` (lines 479-510)
//! - `OperationLedger` & `MemoryOperationLedger` (lines 517-553)
//! - Pipeline ledger transitions (lines 1174-1271)
//! - `FileOperationLedger` & `ledger_parse_record` (lines 1759-2089)

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs;
use std::panic::{self, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, Annotation, FileOperationLedger, HookId, LifecycleRejection,
    MemoryOperationLedger, MemoryOutboxJournal, OpState, OperationId, OperationLedger,
    PipelineOutcome, PrepareDecision, PrepareHook, PrepareInput, Reauthorizer,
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

static COUNTER: AtomicU64 = AtomicU64::new(0);

fn temp_file(tag: &str) -> PathBuf {
    let id = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "id-spec-table-ledger-transitions-{}-{tag}-{id}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir.join("ledger.log")
}

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn envelope(payload: Vec<u8>) -> Envelope {
    let key = signing_key(21);
    let body = Body {
        domain: DOMAIN.to_owned(),
        context: TENANT.to_owned(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: "alice".to_owned(),
        key: key.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_owned(),
        payload_id: PayloadId::of(RAW, &payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    Envelope::sign(body, payload, &key).unwrap()
}

fn context() -> AdmissionContext {
    AdmissionContext::new("alice", TENANT, "admission:write").unwrap()
}

fn gate() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", signing_key(21).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([DOMAIN.to_owned()]),
        dir,
        ScopeBindingAuthorizer,
    )
}

struct AllowReauth;

impl Reauthorizer for AllowReauth {
    fn policy_epoch(&self) -> u64 {
        11
    }

    fn reauthorize(
        &self,
        _receipt: &AdmissionReceipt,
        _context: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        Ok(())
    }
}

struct ToggleVetoHook {
    id: HookId,
    ns: String,
    priority: i32,
    veto: Arc<Mutex<bool>>,
    calls: Arc<AtomicUsize>,
    annotate: Option<(&'static str, Vec<u8>)>,
}

impl PrepareHook for ToggleVetoHook {
    fn id(&self) -> &HookId {
        &self.id
    }

    fn namespace(&self) -> &str {
        &self.ns
    }

    fn priority(&self) -> i32 {
        self.priority
    }

    fn prepare(&self, _input: &PrepareInput<'_>) -> PrepareDecision {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if *self.veto.lock().unwrap() {
            PrepareDecision::Veto {
                reason: "vetoed-by-table".to_owned(),
            }
        } else if let Some((k, v)) = &self.annotate {
            PrepareDecision::Annotate(vec![Annotation::new(&self.ns, *k, v.clone()).unwrap()])
        } else {
            PrepareDecision::Proceed
        }
    }
}

fn run_lifecycle_transition_table(
    ledger: Arc<dyn OperationLedger>,
    reopen: impl Fn() -> Arc<dyn OperationLedger>,
) {
    let op_id = OperationId::new("op-transition-1").unwrap();
    let env_a = envelope(b"payload-a".to_vec());
    let env_b = envelope(b"payload-b".to_vec());
    let ctx = context();

    // State 0: Absent -> None
    assert!(ledger.entry(&op_id).is_none());

    let veto_flag = Arc::new(Mutex::new(true));
    let hook1_calls = Arc::new(AtomicUsize::new(0));
    let hook2_calls = Arc::new(AtomicUsize::new(0));

    let make_pipeline = |l: Arc<dyn OperationLedger>| {
        let mut p = AdmissionPipeline::new(
            gate(),
            Arc::new(AllowReauth),
            l,
            Arc::new(MemoryOutboxJournal::new()),
        );
        p.register_prepare(Arc::new(ToggleVetoHook {
            id: HookId::new("h1").unwrap(),
            ns: "ns/h1".to_owned(),
            priority: 1,
            veto: Arc::new(Mutex::new(false)),
            calls: hook1_calls.clone(),
            annotate: Some(("k1", b"v1".to_vec())),
        }));
        p.register_prepare(Arc::new(ToggleVetoHook {
            id: HookId::new("h2").unwrap(),
            ns: "ns/h2".to_owned(),
            priority: 2,
            veto: veto_flag.clone(),
            calls: hook2_calls.clone(),
            annotate: Some(("k2", b"v2".to_vec())),
        }));
        p
    };

    // Transition 1: None -> Admitted -> Rejected (hook 2 vetoes after hook 1 annotated)
    let err = make_pipeline(ledger.clone())
        .run(op_id.clone(), &env_a, &ctx, |_| Ok(()))
        .unwrap_err();
    assert_eq!(err.stage(), "prepare");
    assert_eq!(err.class(), "vetoed");
    let e1 = reopen().entry(&op_id).expect("entry recorded on veto");
    assert_eq!(e1.state, OpState::Rejected);
    assert_eq!(e1.prepare_cursor, 1);
    assert_eq!(e1.annotations.len(), 1);
    assert_eq!(
        e1.envelope_id,
        env_a
            .id(id_core::id_shape::HashProfile::RawBlake3_256)
            .unwrap()
    );

    // Transition 2: Rejected + different envelope -> Replay refusal (state stays Rejected)
    let rebind_rejected = make_pipeline(reopen())
        .run(op_id.clone(), &env_b, &ctx, |_| Ok(()))
        .unwrap_err();
    assert_eq!(rebind_rejected.stage(), "replay");
    assert_eq!(rebind_rejected.class(), "replay");
    assert_eq!(reopen().entry(&op_id).unwrap().state, OpState::Rejected);

    // Transition 3: Rejected + same envelope -> resets cursor/annotations, commit fails -> Admitted (cursor=2)
    *veto_flag.lock().unwrap() = false;
    let commit_err = make_pipeline(reopen())
        .run(op_id.clone(), &env_a, &ctx, |ci| {
            assert_eq!(ci.annotations.len(), 2);
            Err("transient-store-err".to_owned())
        })
        .unwrap_err();
    assert_eq!(commit_err.stage(), "commit");
    assert_eq!(commit_err.class(), "commit_failed");
    assert_eq!(
        hook1_calls.load(Ordering::SeqCst),
        2,
        "reset from Rejected re-runs hook 1"
    );
    assert_eq!(hook2_calls.load(Ordering::SeqCst), 2);
    let e3 = reopen().entry(&op_id).unwrap();
    assert_eq!(e3.state, OpState::Admitted);
    assert_eq!(e3.prepare_cursor, 2);
    assert_eq!(e3.annotations.len(), 2);

    // Transition 4: Admitted + different envelope -> Replay refusal
    let rebind_admitted = make_pipeline(reopen())
        .run(op_id.clone(), &env_b, &ctx, |_| Ok(()))
        .unwrap_err();
    assert_eq!(rebind_admitted.stage(), "replay");
    assert_eq!(rebind_admitted.class(), "replay");

    // Transition 5: Admitted + same envelope -> resumes at cursor=2 (no hook re-run), commits -> Committed
    let outcome = make_pipeline(reopen())
        .run(op_id.clone(), &env_a, &ctx, |ci| {
            assert_eq!(ci.annotations.len(), 2);
            assert_eq!(ci.annotations[0].key(), "k1");
            assert_eq!(ci.annotations[1].key(), "k2");
            Ok(())
        })
        .unwrap();
    assert_eq!(
        hook1_calls.load(Ordering::SeqCst),
        2,
        "resumed Admitted skips hook 1"
    );
    assert_eq!(
        hook2_calls.load(Ordering::SeqCst),
        2,
        "resumed Admitted skips hook 2"
    );
    let committed_receipt = match outcome {
        PipelineOutcome::Committed {
            receipt,
            annotations,
            policy_epoch,
            ..
        } => {
            assert_eq!(annotations.len(), 2);
            assert_eq!(policy_epoch, 11);
            receipt
        }
        other => panic!("expected Committed, got {other:?}"),
    };
    assert_eq!(reopen().entry(&op_id).unwrap().state, OpState::Committed);

    // Transition 6: Committed + same envelope -> AlreadyCommitted (commit closure never runs)
    let commit_ran = Arc::new(AtomicUsize::new(0));
    let c_ran = commit_ran.clone();
    let replay = make_pipeline(reopen())
        .run(op_id.clone(), &env_a, &ctx, move |_| {
            c_ran.fetch_add(1, Ordering::SeqCst);
            Ok(())
        })
        .unwrap();
    assert_eq!(commit_ran.load(Ordering::SeqCst), 0);
    match replay {
        PipelineOutcome::AlreadyCommitted { receipt } => {
            assert_eq!(receipt.envelope_id(), committed_receipt.envelope_id());
            assert_eq!(receipt.payload_id(), committed_receipt.payload_id());
            assert_eq!(receipt.signer_id(), committed_receipt.signer_id());
            assert_eq!(receipt.tenant_scope(), committed_receipt.tenant_scope());
            assert_eq!(receipt.payload_length(), committed_receipt.payload_length());
        }
        other => panic!("expected AlreadyCommitted, got {other:?}"),
    }

    // Transition 7: Committed + different envelope -> Replay refusal
    let rebind_committed = make_pipeline(reopen())
        .run(op_id, &env_b, &ctx, |_| Ok(()))
        .unwrap_err();
    assert!(matches!(
        rebind_committed,
        LifecycleRejection::Replay { .. }
    ));
    assert_eq!(rebind_committed.stage(), "replay");
    assert_eq!(rebind_committed.class(), "replay");
}

#[test]
fn spec_table_memory_and_file_ledger_transition_parity() {
    let mem = Arc::new(MemoryOperationLedger::new());
    let mem_clone = mem.clone();
    run_lifecycle_transition_table(mem, move || mem_clone.clone());

    let path = temp_file("parity");
    let file_ledger = Arc::new(FileOperationLedger::new(path.clone()));
    let p_clone = path.clone();
    run_lifecycle_transition_table(file_ledger, move || {
        Arc::new(FileOperationLedger::new(p_clone.clone()))
    });
    let _ = fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn spec_table_file_ledger_fail_closed_corruption_cases() {
    let corrupt_lines: &[(&str, &[u8])] = &[
        ("wrong_magic_header", b"adm-ledger-v2 op=61\n"),
        ("truncated_after_op", b"adm-ledger-v1 op=6162\n"),
        (
            "odd_length_hex_op",
            b"adm-ledger-v1 op=abc state=admitted\n",
        ),
        (
            "unknown_state_token",
            b"adm-ledger-v1 op=61 state=pending cursor=0\n",
        ),
        (
            "non_numeric_cursor",
            b"adm-ledger-v1 op=61 state=admitted cursor=xyz\n",
        ),
        ("invalid_utf8_bytes", &[0xff, 0xfe, 0x0a]),
    ];

    let op = OperationId::new("a").unwrap();
    for (name, raw_bytes) in corrupt_lines {
        let path = temp_file(name);
        fs::write(&path, raw_bytes).unwrap();
        let ledger = FileOperationLedger::new(path.clone());
        let panicked = panic::catch_unwind(AssertUnwindSafe(|| ledger.entry(&op))).is_err();
        assert!(panicked, "corrupt ledger case {name} must fail closed");
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }
}

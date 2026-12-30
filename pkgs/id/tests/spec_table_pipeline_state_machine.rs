//! Spec-derived test table (#20793, batch 2): deterministic `AdmissionPipeline`
//! fixed-input state-machine transitions — hook ordering, annotation budgets,
//! `FollowUpSink` retention/drain, reentrancy refusal, `run_async` vs `run`
//! parity, and selective `retry_outbox`.
//!
//! Contract source: `pkgs/id/crates/id-store/src/admission.rs`
//! - `MAX_ANNOTATIONS_PER_HOOK` (8), `MAX_ANNOTATION_BYTES_PER_HOOK` (1024),
//!   `MAX_ANNOTATIONS_TOTAL` (64) (lines 75-83)
//! - `AdmissionPipeline::{register_prepare, register_outbox}` (lines 877-889)
//! - `AdmissionPipeline::{run_async, run, check_annotations, retry_outbox}` (lines 905-1383)
//!
//! ABI.md drift audit (20261228-031324, base `12400e873ebd`, Refs #20792, Refs #20785):
//! Verified pure safe Rust with zero `unsafe` blocks, zero `extern "C"` or
//! `#[no_mangle]` FFI exports, and zero Roc host ABI shims; no drift against
//! `pkgs/id/examples/roc-world/ABI.md` or `pkgs/id/examples/roc-web-wasm/ABI.md`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, Annotation, HookId, LifecycleRejection, MAX_ANNOTATION_BYTES_PER_HOOK,
    MAX_ANNOTATIONS_PER_HOOK, MAX_ANNOTATIONS_TOTAL, MemoryOperationLedger, MemoryOutboxJournal,
    OpState, OperationId, OperationLedger, OutboxEvent, OutboxHook, OutboxJournal, PipelineOutcome,
    PrepareDecision, PrepareHook, PrepareInput, Reauthorizer,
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
    let key = signing_key(51);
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
    dir.register("alice", signing_key(51).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([DOMAIN.to_owned()]),
        dir,
        ScopeBindingAuthorizer,
    )
}

struct FixedReauth(u64);

impl Reauthorizer for FixedReauth {
    fn policy_epoch(&self) -> u64 {
        self.0
    }

    fn reauthorize(
        &self,
        _receipt: &AdmissionReceipt,
        _context: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        Ok(())
    }
}

struct FnPrepare {
    id: HookId,
    ns: String,
    priority: i32,
    f: Box<dyn Fn(&PrepareInput<'_>) -> PrepareDecision + Send + Sync>,
}

impl PrepareHook for FnPrepare {
    fn id(&self) -> &HookId {
        &self.id
    }

    fn namespace(&self) -> &str {
        &self.ns
    }

    fn priority(&self) -> i32 {
        self.priority
    }

    fn prepare(&self, input: &PrepareInput<'_>) -> PrepareDecision {
        (self.f)(input)
    }
}

struct FnOutbox {
    id: HookId,
    priority: i32,
    f: Mutex<Box<dyn FnMut(&OutboxEvent) -> Result<(), String> + Send>>,
}

impl OutboxHook for FnOutbox {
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

#[test]
fn spec_table_hook_priority_and_id_tiebreak_order() {
    let trace = Arc::new(Mutex::new(Vec::<String>::new()));
    let mut pipeline = AdmissionPipeline::new(
        gate(),
        Arc::new(FixedReauth(5)),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );

    // Register out of order with negative, zero, and positive priorities + ties
    let prepare_specs = [
        ("prep-z", 0),
        ("prep-a", 0),
        ("prep-hi", 10),
        ("prep-neg", -5),
    ];
    for (id, prio) in prepare_specs {
        let t = trace.clone();
        let label = format!("P:{id}");
        pipeline.register_prepare(Arc::new(FnPrepare {
            id: HookId::new(id).unwrap(),
            ns: format!("ns/{id}"),
            priority: prio,
            f: Box::new(move |_| {
                t.lock().unwrap().push(label.clone());
                PrepareDecision::Proceed
            }),
        }));
    }

    let outbox_specs = [("out-b", 1), ("out-a", 1), ("out-first", -1)];
    for (id, prio) in outbox_specs {
        let t = trace.clone();
        let label = format!("O:{id}");
        pipeline.register_outbox(Arc::new(FnOutbox {
            id: HookId::new(id).unwrap(),
            priority: prio,
            f: Mutex::new(Box::new(move |_| {
                t.lock().unwrap().push(label.clone());
                Ok(())
            })),
        }));
    }

    pipeline
        .run(
            OperationId::new("op-order-1").unwrap(),
            &envelope(b"order".to_vec()),
            &context(),
            |_| {
                trace.lock().unwrap().push("COMMIT".to_owned());
                Ok(())
            },
        )
        .unwrap();

    assert_eq!(
        *trace.lock().unwrap(),
        vec![
            "P:prep-neg",
            "P:prep-a",
            "P:prep-z",
            "P:prep-hi",
            "COMMIT",
            "O:out-first",
            "O:out-a",
            "O:out-b",
        ]
    );
}

#[test]
fn spec_table_annotation_budget_and_namespace_boundaries() {
    // Table of (case_name, hook_ns, annotations_to_emit, expect_ok)
    let cases: Vec<(&str, &str, Vec<Annotation>, bool)> = vec![
        (
            "exact_per_hook_count_8",
            "ns/ok",
            (0..MAX_ANNOTATIONS_PER_HOOK)
                .map(|i| Annotation::new("ns/ok", format!("k{i}"), vec![1]).unwrap())
                .collect(),
            true,
        ),
        (
            "over_per_hook_count_9",
            "ns/ok",
            (0..=MAX_ANNOTATIONS_PER_HOOK)
                .map(|i| Annotation::new("ns/ok", format!("k{i}"), vec![1]).unwrap())
                .collect(),
            false,
        ),
        (
            "exact_per_hook_bytes_1024",
            "ns/ok",
            vec![
                Annotation::new("ns/ok", "blob", vec![0xaa; MAX_ANNOTATION_BYTES_PER_HOOK])
                    .unwrap(),
            ],
            true,
        ),
        (
            "over_per_hook_bytes_1025",
            "ns/ok",
            vec![
                Annotation::new(
                    "ns/ok",
                    "blob",
                    vec![0xaa; MAX_ANNOTATION_BYTES_PER_HOOK + 1],
                )
                .unwrap(),
            ],
            false,
        ),
        (
            "foreign_namespace_refused",
            "ns/registered",
            vec![Annotation::new("ns/other", "k", vec![1]).unwrap()],
            false,
        ),
    ];

    for (name, ns, anns, expect_ok) in cases {
        let mut pipeline = AdmissionPipeline::new(
            gate(),
            Arc::new(FixedReauth(1)),
            Arc::new(MemoryOperationLedger::new()),
            Arc::new(MemoryOutboxJournal::new()),
        );
        pipeline.register_prepare(Arc::new(FnPrepare {
            id: HookId::new("budget-hook").unwrap(),
            ns: ns.to_owned(),
            priority: 0,
            f: Box::new(move |_| PrepareDecision::Annotate(anns.clone())),
        }));

        let res = pipeline.run(
            OperationId::new(format!("op-{name}")).unwrap(),
            &envelope(b"budget".to_vec()),
            &context(),
            |_| Ok(()),
        );
        if expect_ok {
            assert!(res.is_ok(), "case {name} should succeed");
        } else {
            let err = res.expect_err(&format!("case {name} should fail HookContract"));
            assert_eq!(err.stage(), "prepare", "case {name}");
            assert_eq!(err.class(), "hook_contract", "case {name}");
            assert!(matches!(err, LifecycleRejection::HookContract { .. }));
        }
    }

    // Total annotation budget across hooks: 8 hooks * 8 = 64 succeeds; 9th hook adding 1 fails (65 > 64)
    let make_total_pipeline = |extra_ninth: bool| {
        let mut p = AdmissionPipeline::new(
            gate(),
            Arc::new(FixedReauth(1)),
            Arc::new(MemoryOperationLedger::new()),
            Arc::new(MemoryOutboxJournal::new()),
        );
        let full_hooks = MAX_ANNOTATIONS_TOTAL / MAX_ANNOTATIONS_PER_HOOK;
        for h in 0..full_hooks {
            let ns = format!("ns/h{h}");
            let ns_clone = ns.clone();
            p.register_prepare(Arc::new(FnPrepare {
                id: HookId::new(format!("h-{h:02}")).unwrap(),
                ns,
                priority: h as i32,
                f: Box::new(move |_| {
                    PrepareDecision::Annotate(
                        (0..MAX_ANNOTATIONS_PER_HOOK)
                            .map(|i| Annotation::new(&ns_clone, format!("k{i}"), vec![1]).unwrap())
                            .collect(),
                    )
                }),
            }));
        }
        if extra_ninth {
            p.register_prepare(Arc::new(FnPrepare {
                id: HookId::new("h-overflow").unwrap(),
                ns: "ns/overflow".to_owned(),
                priority: 99,
                f: Box::new(|_| {
                    PrepareDecision::Annotate(vec![
                        Annotation::new("ns/overflow", "k0", vec![1]).unwrap(),
                    ])
                }),
            }));
        }
        p
    };

    let ok_64 = make_total_pipeline(false)
        .run(
            OperationId::new("op-total-64").unwrap(),
            &envelope(b"total64".to_vec()),
            &context(),
            |_| Ok(()),
        )
        .unwrap();
    match ok_64 {
        PipelineOutcome::Committed { annotations, .. } => {
            assert_eq!(annotations.len(), MAX_ANNOTATIONS_TOTAL);
        }
        other => panic!("expected Committed, got {other:?}"),
    }

    let err_65 = make_total_pipeline(true)
        .run(
            OperationId::new("op-total-65").unwrap(),
            &envelope(b"total65".to_vec()),
            &context(),
            |_| Ok(()),
        )
        .unwrap_err();
    assert_eq!(err_65.stage(), "prepare");
    assert_eq!(err_65.class(), "hook_contract");
}

#[test]
fn spec_table_follow_up_retention_and_reentrancy_refusal() {
    let ledger = Arc::new(MemoryOperationLedger::new());
    let pipeline = Arc::new(Mutex::new(AdmissionPipeline::new(
        gate(),
        Arc::new(FixedReauth(3)),
        ledger.clone(),
        Arc::new(MemoryOutboxJournal::new()),
    )));

    let fu_env = envelope(b"follow-up-payload".to_vec());
    let fu_env_clone = fu_env.clone();
    pipeline
        .lock()
        .unwrap()
        .register_prepare(Arc::new(FnPrepare {
            id: HookId::new("fu-hook").unwrap(),
            ns: "ns/fu".to_owned(),
            priority: 0,
            f: Box::new(move |input| {
                input.follow_ups.request(
                    OperationId::new("op-followup-1").unwrap(),
                    fu_env_clone.clone(),
                );
                PrepareDecision::Proceed
            }),
        }));

    let op = OperationId::new("op-parent-1").unwrap();
    let parent_env = envelope(b"parent-payload".to_vec());

    // First attempt fails at commit -> follow-up is retained in Admitted ledger entry
    let err = pipeline
        .lock()
        .unwrap()
        .run(op.clone(), &parent_env, &context(), |_| {
            Err("commit-temp-fail".to_owned())
        })
        .unwrap_err();
    assert_eq!(err.class(), "commit_failed");
    assert_eq!(ledger.entry(&op).unwrap().follow_ups.len(), 1);

    // Retry commits without re-running hook -> follow-up is drained into Committed outcome
    let outcome = pipeline
        .lock()
        .unwrap()
        .run(op, &parent_env, &context(), |_| Ok(()))
        .unwrap();
    match outcome {
        PipelineOutcome::Committed { follow_ups, .. } => {
            assert_eq!(follow_ups.len(), 1);
            assert_eq!(follow_ups[0].operation_id.as_str(), "op-followup-1");
            assert_eq!(
                follow_ups[0]
                    .envelope
                    .id(id_core::id_shape::HashProfile::RawBlake3_256)
                    .unwrap(),
                fu_env
                    .id(id_core::id_shape::HashProfile::RawBlake3_256)
                    .unwrap()
            );
        }
        other => panic!("expected Committed, got {other:?}"),
    }

    // Reentrancy refusal: same operation ID re-entering while in flight
    let reentrant_pipeline = Arc::new(AdmissionPipeline::new(
        gate(),
        Arc::new(FixedReauth(3)),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    ));
    let p_inner = reentrant_pipeline.clone();
    let env_inner = parent_env.clone();
    let reentrant_op = OperationId::new("op-reentrant-1").unwrap();
    let reentrant_op_clone = reentrant_op.clone();
    let inner_seen = Arc::new(AtomicBool::new(false));
    let inner_seen_clone = inner_seen.clone();

    reentrant_pipeline
        .run(reentrant_op, &parent_env, &context(), move |_| {
            let err = p_inner
                .run(reentrant_op_clone, &env_inner, &context(), |_| Ok(()))
                .unwrap_err();
            assert_eq!(err.stage(), "replay");
            assert_eq!(err.class(), "reentrant");
            inner_seen_clone.store(true, Ordering::SeqCst);
            Ok(())
        })
        .unwrap();
    assert!(inner_seen.load(Ordering::SeqCst));
}

#[tokio::test]
async fn spec_table_run_async_commit_failure_resume_and_selective_outbox_retry() {
    let ledger = Arc::new(MemoryOperationLedger::new());
    let journal = Arc::new(MemoryOutboxJournal::new());
    let mut pipeline = AdmissionPipeline::new(
        gate(),
        Arc::new(FixedReauth(8)),
        ledger.clone(),
        journal.clone(),
    );

    let fail_a = Arc::new(AtomicBool::new(true));
    let fail_a_c = fail_a.clone();
    pipeline.register_outbox(Arc::new(FnOutbox {
        id: HookId::new("outbox-a").unwrap(),
        priority: 0,
        f: Mutex::new(Box::new(move |_| {
            if fail_a_c.load(Ordering::SeqCst) {
                Err("a-down".to_owned())
            } else {
                Ok(())
            }
        })),
    }));
    pipeline.register_outbox(Arc::new(FnOutbox {
        id: HookId::new("outbox-b").unwrap(),
        priority: 1,
        f: Mutex::new(Box::new(|_| Ok(()))),
    }));

    let op = OperationId::new("op-async-table-1").unwrap();
    let env = envelope(b"async-payload".to_vec());

    // Async commit failure leaves Admitted
    let err = pipeline
        .run_async(op.clone(), &env, &context(), |_| {
            Box::pin(async { Err("async-commit-err".to_owned()) })
        })
        .await
        .unwrap_err();
    assert_eq!(err.stage(), "commit");
    assert_eq!(err.class(), "commit_failed");
    assert_eq!(ledger.entry(&op).unwrap().state, OpState::Admitted);

    // Async retry commits; outbox-a fails (pending), outbox-b succeeds
    let outcome = pipeline
        .run_async(op.clone(), &env, &context(), |_| Box::pin(async { Ok(()) }))
        .await
        .unwrap();
    match outcome {
        PipelineOutcome::Committed {
            pending_outbox,
            policy_epoch,
            ..
        } => {
            assert_eq!(pending_outbox, vec![HookId::new("outbox-a").unwrap()]);
            assert_eq!(policy_epoch, 8);
        }
        other => panic!("expected Committed, got {other:?}"),
    }
    assert_eq!(ledger.entry(&op).unwrap().state, OpState::Committed);
    assert_eq!(journal.pending().unwrap().len(), 1);

    // Selective retry clears outbox-a once healthy
    fail_a.store(false, Ordering::SeqCst);
    assert!(pipeline.retry_outbox().unwrap().is_empty());
    assert!(journal.pending().unwrap().is_empty());
}

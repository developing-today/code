//! Ordered prepare-veto short-circuit and clean retry oracle for MetaProtocolAdmission
//! (P-ING-03, issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, HookId, MemoryOperationLedger, MemoryOutboxJournal, OpState, OperationId,
    OperationLedger, OutboxEvent, OutboxHook, PrepareDecision, PrepareHook, PrepareInput,
    Reauthorizer,
};
use id::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use id_sync::protocol::{
    META_PROTOCOL_DOMAIN, MetaProtocolAdmission, MetaProtocolAdmissionOutcome, MetaRequest,
};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const TENANT_A: &str = "tenant-a";

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn carrier(signer: &str, k: &SigningKey, payload: Vec<u8>) -> Envelope {
    let body = Body {
        domain: META_PROTOCOL_DOMAIN.to_string(),
        context: TENANT_A.to_string(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: signer.to_string(),
        key: k.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_string(),
        payload_id: PayloadId::of(RAW, &payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    Envelope::sign(body, payload, k).unwrap()
}

fn ctx(principal: &str) -> AdmissionContext {
    AdmissionContext::new(principal, TENANT_A, "admission:write").unwrap()
}

fn gate() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([META_PROTOCOL_DOMAIN.to_string()]),
        dir,
        ScopeBindingAuthorizer,
    )
}

struct TraceReauth(Arc<Mutex<Vec<String>>>);

impl Reauthorizer for TraceReauth {
    fn policy_epoch(&self) -> u64 {
        2
    }
    fn reauthorize(
        &self,
        _receipt: &AdmissionReceipt,
        _context: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        self.0.lock().unwrap().push("reauthorize".to_string());
        Ok(())
    }
}

struct TogglePrepare {
    id: HookId,
    ns: &'static str,
    veto: Arc<AtomicBool>,
    trace: Arc<Mutex<Vec<String>>>,
}

impl PrepareHook for TogglePrepare {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn namespace(&self) -> &str {
        self.ns
    }
    fn prepare(&self, _input: &PrepareInput<'_>) -> PrepareDecision {
        self.trace
            .lock()
            .unwrap()
            .push(format!("prepare:{}", self.id.as_str()));
        if self.veto.load(Ordering::SeqCst) {
            PrepareDecision::Veto {
                reason: "rate-limited".to_string(),
            }
        } else {
            PrepareDecision::Proceed
        }
    }
}

struct TraceOutbox {
    id: HookId,
    trace: Arc<Mutex<Vec<String>>>,
}

impl OutboxHook for TraceOutbox {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn deliver(&self, _event: &OutboxEvent) -> Result<(), String> {
        self.trace
            .lock()
            .unwrap()
            .push(format!("outbox:{}", self.id.as_str()));
        Ok(())
    }
}

#[test]
fn meta_protocol_prepare_veto_short_circuits_and_retries_cleanly() {
    let trace = Arc::new(Mutex::new(Vec::new()));
    let veto_h2 = Arc::new(AtomicBool::new(true));
    let ledger = Arc::new(MemoryOperationLedger::new());
    let mut pipeline = AdmissionPipeline::new(
        gate(),
        Arc::new(TraceReauth(trace.clone())),
        ledger.clone(),
        Arc::new(MemoryOutboxJournal::new()),
    );
    pipeline.register_prepare(Arc::new(TogglePrepare {
        id: HookId::new("m1").unwrap(),
        ns: "ns/m1",
        veto: Arc::new(AtomicBool::new(false)),
        trace: trace.clone(),
    }));
    pipeline.register_prepare(Arc::new(TogglePrepare {
        id: HookId::new("m2").unwrap(),
        ns: "ns/m2",
        veto: veto_h2.clone(),
        trace: trace.clone(),
    }));
    pipeline.register_prepare(Arc::new(TogglePrepare {
        id: HookId::new("m3").unwrap(),
        ns: "ns/m3",
        veto: Arc::new(AtomicBool::new(false)),
        trace: trace.clone(),
    }));
    pipeline.register_outbox(Arc::new(TraceOutbox {
        id: HookId::new("ob1").unwrap(),
        trace: trace.clone(),
    }));

    let admission = MetaProtocolAdmission::new(pipeline);
    let alice = key(11);
    let env = carrier(
        "alice",
        &alice,
        postcard::to_allocvec(&MetaRequest::List).unwrap(),
    );
    let op_id = OperationId::new("meta-veto-op-1").unwrap();
    let commits = AtomicUsize::new(0);

    let err = admission
        .admit_request(op_id.clone(), &env, &ctx("alice"), |_| {
            commits.fetch_add(1, Ordering::SeqCst);
            Ok(())
        })
        .unwrap_err();
    assert_eq!(err.stage(), "prepare");
    assert_eq!(err.class(), "vetoed");
    assert_eq!(commits.load(Ordering::SeqCst), 0);
    assert_eq!(*trace.lock().unwrap(), ["prepare:m1", "prepare:m2"]);
    // A vetoed operation IS recorded in the ledger, as Rejected
    // (production contract: OpState::Rejected — the entry is what makes
    // a vetoed operation resumable); the veto still aborts the commit.
    let entry = ledger
        .entry(&op_id)
        .expect("vetoed operation is recorded in the ledger");
    assert_eq!(entry.state, OpState::Rejected);

    trace.lock().unwrap().clear();
    veto_h2.store(false, Ordering::SeqCst);
    let outcome = admission
        .admit_request(op_id, &env, &ctx("alice"), |req| {
            commits.fetch_add(1, Ordering::SeqCst);
            Ok(matches!(req, MetaRequest::List))
        })
        .unwrap();
    assert!(matches!(
        outcome,
        MetaProtocolAdmissionOutcome::Committed { result: true, .. }
    ));
    assert_eq!(commits.load(Ordering::SeqCst), 1);
    assert_eq!(
        *trace.lock().unwrap(),
        [
            "prepare:m1",
            "prepare:m2",
            "prepare:m3",
            "reauthorize",
            "outbox:ob1"
        ]
    );
}

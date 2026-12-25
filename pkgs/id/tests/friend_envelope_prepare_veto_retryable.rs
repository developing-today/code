//! Ordered prepare-veto short-circuit and clean retry oracle for FriendEnvelopeAdmission
//! (P-ING-01, issue #10192).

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
use id_core::signed_envelope::{Body, Envelope as SignedEnvelope, PayloadId, SUITE_ED25519};
use id_sync::envelope::{
    Envelope as FriendEnvelope, EnvelopeKind, FRIEND_ENVELOPE_DOMAIN, FriendEnvelopeAdmission,
    FriendEnvelopeAdmissionOutcome,
};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const TENANT_A: &str = "tenant-a";

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn hex_pub(k: &SigningKey) -> String {
    k.verifying_key()
        .to_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn signed_friend(from_key: &SigningKey, to_key: &SigningKey, at: u64) -> FriendEnvelope {
    FriendEnvelope::signed(
        from_key,
        EnvelopeKind::FriendRequest,
        &hex_pub(from_key),
        &hex_pub(to_key),
        "world-home",
        None,
        at,
    )
    .unwrap()
}

fn carrier(signer_id: &str, signer_key: &SigningKey, payload: Vec<u8>) -> SignedEnvelope {
    let body = Body {
        domain: FRIEND_ENVELOPE_DOMAIN.to_string(),
        context: TENANT_A.to_string(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: signer_id.to_string(),
        key: signer_key.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_string(),
        payload_id: PayloadId::of(RAW, &payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    SignedEnvelope::sign(body, payload, signer_key).unwrap()
}

fn ctx(principal: &str) -> AdmissionContext {
    AdmissionContext::new(principal, TENANT_A, "admission:write").unwrap()
}

fn gate() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([FRIEND_ENVELOPE_DOMAIN.to_string()]),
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
                reason: "quota-exceeded".to_string(),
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
fn prepare_veto_in_hook2_short_circuits_and_clears_for_retry() {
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
        id: HookId::new("h1").unwrap(),
        ns: "ns/h1",
        veto: Arc::new(AtomicBool::new(false)),
        trace: trace.clone(),
    }));
    pipeline.register_prepare(Arc::new(TogglePrepare {
        id: HookId::new("h2").unwrap(),
        ns: "ns/h2",
        veto: veto_h2.clone(),
        trace: trace.clone(),
    }));
    pipeline.register_prepare(Arc::new(TogglePrepare {
        id: HookId::new("h3").unwrap(),
        ns: "ns/h3",
        veto: Arc::new(AtomicBool::new(false)),
        trace: trace.clone(),
    }));
    pipeline.register_outbox(Arc::new(TraceOutbox {
        id: HookId::new("ob1").unwrap(),
        trace: trace.clone(),
    }));

    let admission = FriendEnvelopeAdmission::new(pipeline);
    let alice = key(11);
    let bob = key(22);
    let friend = signed_friend(&alice, &bob, 150);
    let env = carrier("alice", &alice, serde_json::to_vec(&friend).unwrap());
    let op_id = OperationId::new("friend-veto-op-1").unwrap();

    let commits = AtomicUsize::new(0);
    let err = admission
        .admit(op_id.clone(), &env, &ctx("alice"), |_| {
            commits.fetch_add(1, Ordering::SeqCst);
            Ok(())
        })
        .unwrap_err();
    assert_eq!(err.stage(), "prepare");
    assert_eq!(err.class(), "vetoed");
    assert_eq!(commits.load(Ordering::SeqCst), 0);
    assert_eq!(*trace.lock().unwrap(), ["prepare:h1", "prepare:h2"]);
    // A vetoed operation IS recorded in the ledger, as Rejected
    // (production contract: OpState::Rejected — the entry is what makes
    // a vetoed operation resumable); the veto still aborts the commit.
    let entry = ledger
        .entry(&op_id)
        .expect("vetoed operation is recorded in the ledger");
    assert_eq!(entry.state, OpState::Rejected);

    // Clearing the veto lets the same OperationId proceed through all hooks and commit.
    trace.lock().unwrap().clear();
    veto_h2.store(false, Ordering::SeqCst);
    let outcome = admission
        .admit(op_id, &env, &ctx("alice"), |e| {
            commits.fetch_add(1, Ordering::SeqCst);
            Ok(e.id.clone())
        })
        .unwrap();
    assert!(matches!(
        outcome,
        FriendEnvelopeAdmissionOutcome::Committed { .. }
    ));
    assert_eq!(commits.load(Ordering::SeqCst), 1);
    assert_eq!(
        *trace.lock().unwrap(),
        [
            "prepare:h1",
            "prepare:h2",
            "prepare:h3",
            "reauthorize",
            "outbox:ob1"
        ]
    );
}

//! Three-hook prepare veto short-circuit oracle for `WebRouteAdmission` (P-ING-04, issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use ed25519_dalek::SigningKey;
use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use id_store::admission::{
    AdmissionPipeline, Annotation, HookId, MemoryOperationLedger, MemoryOutboxJournal,
    OperationId, OutboxEvent, OutboxHook, PrepareDecision, PrepareHook, PrepareInput,
    Reauthorizer,
};
use id_web::admission::{
    WEB_ROUTE_DOMAIN, WebRouteAdmission, WebRouteAdmissionOutcome, WebRouteRequest,
};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const TENANT_A: &str = "tenant-a";

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn route_payload(method: &str, path: &str) -> Vec<u8> {
    serde_json::to_vec(&WebRouteRequest {
        method: method.to_owned(),
        path: path.to_owned(),
        body_sha256: None,
    })
    .unwrap()
}

fn carrier(signer: &str, k: &SigningKey, payload: Vec<u8>) -> Envelope {
    let body = Body {
        domain: WEB_ROUTE_DOMAIN.to_owned(),
        context: TENANT_A.to_owned(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: signer.to_owned(),
        key: k.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_owned(),
        payload_id: PayloadId::of(RAW, &payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    Envelope::sign(body, payload, k).unwrap()
}

fn ctx(principal: &str) -> AdmissionContext {
    AdmissionContext::new(principal, TENANT_A, "admission:write").unwrap()
}

fn op(id: &str) -> OperationId {
    OperationId::new(id).unwrap()
}

fn gate_alice() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([WEB_ROUTE_DOMAIN.to_owned()]),
        dir,
        ScopeBindingAuthorizer,
    )
}

struct AlwaysAllow;
impl Reauthorizer for AlwaysAllow {
    fn policy_epoch(&self) -> u64 {
        1
    }
    fn reauthorize(
        &self,
        _receipt: &AdmissionReceipt,
        _context: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        Ok(())
    }
}

struct StepPrepare {
    id: HookId,
    prio: i32,
    veto: bool,
    ran: Arc<Mutex<Vec<String>>>,
}

impl PrepareHook for StepPrepare {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn namespace(&self) -> &str {
        "ns/step"
    }
    fn priority(&self) -> i32 {
        self.prio
    }
    fn prepare(&self, _input: &PrepareInput<'_>) -> PrepareDecision {
        self.ran.lock().unwrap().push(self.id.as_str().to_owned());
        if self.veto {
            PrepareDecision::Reject {
                reason: "vetoed at step 2".to_owned(),
            }
        } else {
            PrepareDecision::Proceed {
                annotations: Vec::new(),
                follow_ups: Vec::new(),
            }
        }
    }
}

#[test]
fn prepare_veto_short_circuits_downstream_hooks_and_commit() {
    let ran = Arc::new(Mutex::new(Vec::new()));
    let mut pipeline = AdmissionPipeline::new(
        gate_alice(),
        Arc::new(AlwaysAllow),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    pipeline.register_prepare(Arc::new(StepPrepare {
        id: HookId::new("h1").unwrap(),
        prio: 1,
        veto: false,
        ran: ran.clone(),
    }));
    pipeline.register_prepare(Arc::new(StepPrepare {
        id: HookId::new("h2").unwrap(),
        prio: 2,
        veto: true,
        ran: ran.clone(),
    }));
    pipeline.register_prepare(Arc::new(StepPrepare {
        id: HookId::new("h3").unwrap(),
        prio: 3,
        veto: false,
        ran: ran.clone(),
    }));
    let admission = WebRouteAdmission::new(pipeline);
    let alice = key(11);
    let commits = Arc::new(AtomicUsize::new(0));
    let env = carrier("alice", &alice, route_payload("POST", "/items/1"));
    let err = admission.admit_route(op("op-veto-sc"), &env, &ctx("alice"), |_req| {
        commits.fetch_add(1, Ordering::SeqCst);
        Ok("ok")
    }).unwrap_err();
    assert_eq!(err.stage(), "prepare");
    assert_eq!(*ran.lock().unwrap(), vec!["h1", "h2"]);
    assert_eq!(commits.load(Ordering::SeqCst), 0);
}

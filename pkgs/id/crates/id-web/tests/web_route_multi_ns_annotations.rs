#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use ed25519_dalek::SigningKey;
use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use id_store::admission::{
    AdmissionPipeline, HookId, MemoryOperationLedger, MemoryOutboxJournal, OperationId,
    PrepareDecision, PrepareHook, PrepareInput, Reauthorizer,
};
use id_web::admission::{
    WEB_ROUTE_DOMAIN, WebRouteAdmission, WebRouteAdmissionOutcome, WebRouteRequest,
};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const TENANT_A: &str = "tenant-a";

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn carrier(domain: &str, signer: &str, k: &SigningKey, tenant: &str, payload: Vec<u8>) -> Envelope {
    let body = Body {
        domain: domain.to_string(),
        context: tenant.to_string(),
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

fn ctx(principal: &str, tenant: &str) -> AdmissionContext {
    AdmissionContext::new(principal, tenant, "admission:write").unwrap()
}

fn op(id: &str) -> OperationId {
    OperationId::new(id).unwrap()
}

fn gate_alice() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([WEB_ROUTE_DOMAIN.to_string()]),
        dir,
        ScopeBindingAuthorizer,
    )
}

struct AllowReauth(AtomicU64);

impl AllowReauth {
    fn new(epoch: u64) -> Arc<Self> {
        Arc::new(Self(AtomicU64::new(epoch)))
    }
}

impl Reauthorizer for AllowReauth {
    fn policy_epoch(&self) -> u64 {
        self.0.load(Ordering::SeqCst)
    }
    fn reauthorize(
        &self,
        _receipt: &AdmissionReceipt,
        _context: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        Ok(())
    }
}

fn route_payload(method: &str, path: &str) -> Vec<u8> {
    serde_json::to_vec(&WebRouteRequest {
        method: method.to_string(),
        path: path.to_string(),
        body_sha256: None,
    })
    .unwrap()
}

use id_store::admission::Annotation;

struct NsPrep(HookId, &'static str, &'static str, &'static str);
impl PrepareHook for NsPrep {
    fn id(&self) -> &HookId {
        &self.0
    }
    fn namespace(&self) -> &str {
        self.1
    }
    fn prepare(&self, _input: &PrepareInput<'_>) -> PrepareDecision {
        PrepareDecision::Annotate(vec![
            Annotation::new(self.1, self.2, self.3.as_bytes().to_vec()).unwrap(),
        ])
    }
}

#[test]
fn web_route_multi_namespace_prepare_annotations_preserved() {
    let mut pipeline = AdmissionPipeline::new(
        gate_alice(),
        AllowReauth::new(1),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    pipeline.register_prepare(Arc::new(NsPrep(
        HookId::new("h1").unwrap(),
        "audit",
        "trace",
        "t-1",
    )));
    pipeline.register_prepare(Arc::new(NsPrep(
        HookId::new("h2").unwrap(),
        "risk",
        "tier",
        "low",
    )));
    let admission = WebRouteAdmission::new(pipeline);
    let env = carrier(
        WEB_ROUTE_DOMAIN,
        "alice",
        &key(11),
        TENANT_A,
        route_payload("POST", "/mns"),
    );

    let out = admission
        .admit_route(op("web-mns-1"), &env, &ctx("alice", TENANT_A), |_| Ok(()))
        .unwrap();
    match out {
        WebRouteAdmissionOutcome::Committed { annotations, .. } => {
            assert_eq!(annotations.len(), 2);
            assert!(
                annotations
                    .iter()
                    .any(|a| a.namespace() == "audit" && a.key() == "trace")
            );
            assert!(
                annotations
                    .iter()
                    .any(|a| a.namespace() == "risk" && a.key() == "tier")
            );
        }
        other => panic!("expected Committed, got {other:?}"),
    }
}

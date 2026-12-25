//! Durable cross-signer OperationId rebind refusal oracle for `WebRouteAdmission` (P-ING-04, issue #10192).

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
    AdmissionPipeline, Annotation, FileOperationLedger, FileOutboxJournal, HookId,
    MemoryOperationLedger, MemoryOutboxJournal, OperationId, OutboxEvent, OutboxHook,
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

fn gate_two_signers() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    dir.register("bob", key(22).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([WEB_ROUTE_DOMAIN.to_owned()]),
        dir,
        ScopeBindingAuthorizer,
    )
}

#[test]
fn durable_operation_id_rebind_by_different_signer_is_refused_after_restart() {
    let durable_dir = tempfile::tempdir().unwrap();
    let alice = key(11);
    let bob = key(22);
    let env_a = carrier("alice", &alice, route_payload("POST", "/items/1"));
    let env_b = carrier("bob", &bob, route_payload("POST", "/items/2"));
    {
        let admission = WebRouteAdmission::durable(
            durable_dir.path(),
            gate_two_signers(),
            Arc::new(AlwaysAllow),
        );
        let outcome = admission
            .admit_route(op("op-rebind"), &env_a, &ctx("alice"), |req| {
                Ok(req.path.clone())
            })
            .unwrap();
        assert!(matches!(
            outcome,
            WebRouteAdmissionOutcome::Committed { .. }
        ));
    }

    let admission = WebRouteAdmission::durable(
        durable_dir.path(),
        gate_two_signers(),
        Arc::new(AlwaysAllow),
    );
    let err = admission
        .admit_route(op("op-rebind"), &env_b, &ctx("bob"), |req| {
            Ok(req.path.clone())
        })
        .unwrap_err();
    assert_eq!(err.stage(), "replay");
}

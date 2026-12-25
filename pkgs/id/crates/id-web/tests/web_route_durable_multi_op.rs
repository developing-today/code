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
    AdmissionPipeline, Annotation, FileOperationLedger, FileOutboxJournal, HookId,
    MemoryOperationLedger, MemoryOutboxJournal, OperationId, OperationLedger, OutboxEvent,
    OutboxHook, PrepareDecision, PrepareHook, PrepareInput, Reauthorizer,
};
use id_web::admission::{
    WEB_ROUTE_DOMAIN, WebRouteAdmission, WebRouteAdmissionOutcome, WebRouteRequest,
};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const TENANT_A: &str = "tenant-a";
const TENANT_B: &str = "tenant-b";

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

fn route_payload(method: &str, path: &str) -> Vec<u8> {
    let req = WebRouteRequest {
        method: method.to_string(),
        path: path.to_string(),
        body_sha256: None,
    };
    serde_json::to_vec(&req).unwrap()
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

#[test]
fn web_route_durable_multi_op_survives_restart_with_mixed_replay_and_new() {
    let tmp = tempfile::tempdir().unwrap();
    let mut envs = Vec::new();
    for i in 0..8u32 {
        envs.push(carrier(
            WEB_ROUTE_DOMAIN,
            "alice",
            &key(11),
            TENANT_A,
            route_payload("POST", &format!("/v1/op/{i}")),
        ));
    }

    {
        let admission = WebRouteAdmission::durable(tmp.path(), gate_alice(), AllowReauth::new(1));
        for (i, env) in envs.iter().take(4).enumerate() {
            let out = admission
                .admit_route(
                    op(&format!("dur-op-{i}")),
                    env,
                    &ctx("alice", TENANT_A),
                    |_| Ok(i),
                )
                .unwrap();
            assert!(matches!(out, WebRouteAdmissionOutcome::Committed { .. }));
        }
    }

    let admission = WebRouteAdmission::durable(tmp.path(), gate_alice(), AllowReauth::new(1));
    for (i, env) in envs.iter().enumerate() {
        let out = admission
            .admit_route(
                op(&format!("dur-op-{i}")),
                env,
                &ctx("alice", TENANT_A),
                |_| Ok(i),
            )
            .unwrap();
        if i < 4 {
            assert!(matches!(
                out,
                WebRouteAdmissionOutcome::AlreadyCommitted { .. }
            ));
        } else {
            assert!(matches!(out, WebRouteAdmissionOutcome::Committed { .. }));
        }
    }
}

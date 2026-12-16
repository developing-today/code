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
    AdmissionPipeline, Annotation, HookId, MemoryOperationLedger, MemoryOutboxJournal, OperationId,
    OperationLedger, OutboxEvent, OutboxHook, PrepareDecision, PrepareHook, PrepareInput,
    Reauthorizer,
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

fn gate_with_alice_bob() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    dir.register("bob", key(22).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([WEB_ROUTE_DOMAIN.to_string()]),
        dir,
        ScopeBindingAuthorizer,
    )
}

struct FlexReauth {
    epoch: AtomicU64,
    revoked: AtomicBool,
    calls: AtomicUsize,
}

impl FlexReauth {
    fn new(epoch: u64) -> Arc<Self> {
        Arc::new(Self {
            epoch: AtomicU64::new(epoch),
            revoked: AtomicBool::new(false),
            calls: AtomicUsize::new(0),
        })
    }
}

impl Reauthorizer for FlexReauth {
    fn policy_epoch(&self) -> u64 {
        self.epoch.load(Ordering::SeqCst)
    }
    fn reauthorize(
        &self,
        _receipt: &AdmissionReceipt,
        _context: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if self.revoked.load(Ordering::SeqCst) {
            Err(AdmissionRejection::Policy {
                problem: "revoked".to_string(),
            })
        } else {
            Ok(())
        }
    }
}

#[test]
fn durable_web_route_persists_replay_and_refuses_rebind_across_restart() {
    let dir = tempfile::tempdir().unwrap();
    let alice = key(11);
    let p1 = serde_json::to_vec(&WebRouteRequest {
        method: "POST".to_string(),
        path: "/api/durable/1".to_string(),
        body_sha256: None,
    })
    .unwrap();
    let p2 = serde_json::to_vec(&WebRouteRequest {
        method: "POST".to_string(),
        path: "/api/durable/2".to_string(),
        body_sha256: None,
    })
    .unwrap();
    let env1 = carrier(WEB_ROUTE_DOMAIN, "alice", &alice, TENANT_A, p1);
    let env2 = carrier(WEB_ROUTE_DOMAIN, "alice", &alice, TENANT_A, p2);

    let first_receipt = {
        let admission =
            WebRouteAdmission::durable(dir.path(), gate_with_alice_bob(), FlexReauth::new(9));
        let out = admission
            .admit_route(op("op-dur-1"), &env1, &ctx("alice", TENANT_A), |_| {
                Ok(42usize)
            })
            .unwrap();
        match out {
            WebRouteAdmissionOutcome::Committed {
                receipt,
                result,
                policy_epoch,
                ..
            } => {
                assert_eq!(result, 42);
                assert_eq!(policy_epoch, 9);
                receipt
            }
            WebRouteAdmissionOutcome::AlreadyCommitted { .. } => panic!("expected fresh commit"),
        }
    };

    let restarted =
        WebRouteAdmission::durable(dir.path(), gate_with_alice_bob(), FlexReauth::new(10));
    let mut commit_called = false;
    let replay = restarted
        .admit_route(op("op-dur-1"), &env1, &ctx("alice", TENANT_A), |_| {
            commit_called = true;
            Ok(99usize)
        })
        .unwrap();
    assert!(
        !commit_called,
        "replay across restart must not re-invoke commit"
    );
    match replay {
        WebRouteAdmissionOutcome::AlreadyCommitted { receipt } => {
            assert_eq!(receipt.envelope_id(), first_receipt.envelope_id());
        }
        WebRouteAdmissionOutcome::Committed { .. } => panic!("expected AlreadyCommitted"),
    }

    let rebind_err = restarted
        .admit_route(op("op-dur-1"), &env2, &ctx("alice", TENANT_A), |_| {
            Ok(0usize)
        })
        .unwrap_err();
    assert_eq!(rebind_err.stage(), "replay");
}

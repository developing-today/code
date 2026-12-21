//! Multi-attempt outbox retry oracle for `AdmissionPipeline::run_transport_verified` (#10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::{Arc, Mutex};

use ed25519_dalek::SigningKey;
use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use id_store::admission::{
    AdmissionClaims, AdmissionPipeline, Annotation, CommitInput, FileOperationLedger,
    FileOutboxJournal, HookId, LifecycleRejection, MemoryOperationLedger, MemoryOutboxJournal,
    OperationId, OutboxEvent, OutboxHook, PipelineOutcome, PrepareDecision, PrepareHook,
    PrepareInput, Reauthorizer,
};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const DOMAIN: &str = "id/bridge-batch";
const TENANT_A: &str = "tenant-a";

#[allow(dead_code)]
fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

#[allow(dead_code)]
fn carrier(domain: &str, signer: &str, k: &SigningKey, tenant: &str, payload: Vec<u8>) -> Envelope {
    let body = Body {
        domain: domain.to_owned(),
        context: tenant.to_owned(),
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

#[allow(dead_code)]
fn ctx(principal: &str, tenant: &str) -> AdmissionContext {
    AdmissionContext::new(principal, tenant, "admission:write").unwrap()
}

#[allow(dead_code)]
fn bridge_claims() -> AdmissionClaims {
    AdmissionClaims::bridge(
        "peer-alpha",
        TENANT_A,
        "ws",
        Some([7u8; 32]),
        vec![[9u8; 32], [3u8; 32], [9u8; 32]],
    )
    .unwrap()
}

#[allow(dead_code)]
fn tv_gate() -> AdmissionGate {
    AdmissionGate::new(
        GatePolicy::admitting([DOMAIN.to_owned()]),
        StaticSignerDirectory::new(),
        ScopeBindingAuthorizer,
    )
}

#[allow(dead_code)]
struct AllowReauth;

impl Reauthorizer for AllowReauth {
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

#[allow(dead_code)]
fn memory_pipeline(reauth: Arc<dyn Reauthorizer>) -> AdmissionPipeline {
    AdmissionPipeline::new(
        tv_gate(),
        reauth,
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    )
}

struct CountdownOutbox {
    id: HookId,
    remaining_failures: Mutex<u8>,
    attempts: Arc<Mutex<u8>>,
}

impl OutboxHook for CountdownOutbox {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn deliver(&self, _event: &OutboxEvent) -> Result<(), String> {
        *self.attempts.lock().unwrap() += 1;
        let mut rem = self.remaining_failures.lock().unwrap();
        if *rem > 0 {
            *rem -= 1;
            return Err("still-down".to_owned());
        }
        Ok(())
    }
}

#[test]
fn tv_outbox_multi_retry_converges_after_three_failures() {
    let attempts = Arc::new(Mutex::new(0u8));
    let mut pipeline = memory_pipeline(Arc::new(AllowReauth));
    pipeline.register_outbox(Arc::new(CountdownOutbox {
        id: HookId::new("flaky").unwrap(),
        remaining_failures: Mutex::new(3),
        attempts: Arc::clone(&attempts),
    }));

    let env = carrier(
        DOMAIN,
        "peer-alpha",
        &key(11),
        TENANT_A,
        b"tv-mretry".to_vec(),
    );
    pipeline
        .run_transport_verified(
            OperationId::new("op-tv-mretry").unwrap(),
            &env,
            &ctx("peer-alpha", TENANT_A),
            bridge_claims(),
            |_r, _c, _cl| Ok(()),
            |_input: &CommitInput<'_>| Ok(()),
        )
        .unwrap();

    let p1 = pipeline.retry_outbox().unwrap();
    assert_eq!(p1.len(), 1);
    assert_eq!(p1[0].as_str(), "flaky");
    let p2 = pipeline.retry_outbox().unwrap();
    assert_eq!(p2.len(), 1);
    assert_eq!(p2[0].as_str(), "flaky");
    assert!(pipeline.retry_outbox().unwrap().is_empty());
    assert!(pipeline.retry_outbox().unwrap().is_empty());
    assert_eq!(*attempts.lock().unwrap(), 4);
}

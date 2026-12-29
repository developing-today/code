//! `AdmissionClaims` author key normalization oracle for `AdmissionPipeline::run_transport_verified` (#10192).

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

struct ClaimsCapturePrepare {
    id: HookId,
    captured: Arc<Mutex<Vec<[u8; 32]>>>,
}

impl PrepareHook for ClaimsCapturePrepare {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn namespace(&self) -> &str {
        "ns/claims"
    }
    fn prepare(&self, input: &PrepareInput<'_>) -> PrepareDecision {
        *self.captured.lock().unwrap() = input.claims.author_keys().to_vec();
        PrepareDecision::Proceed
    }
}

#[test]
fn tv_claims_author_keys_are_sorted_deduped_across_all_stages() {
    let prep_keys = Arc::new(Mutex::new(Vec::new()));
    let reauth_keys = Arc::new(Mutex::new(Vec::new()));
    let commit_keys = Arc::new(Mutex::new(Vec::new()));

    let mut pipeline = memory_pipeline(Arc::new(AllowReauth));
    pipeline.register_prepare(Arc::new(ClaimsCapturePrepare {
        id: HookId::new("capture").unwrap(),
        captured: Arc::clone(&prep_keys),
    }));

    let expected = vec![[3u8; 32], [9u8; 32]];
    let rk = Arc::clone(&reauth_keys);
    let ck = Arc::clone(&commit_keys);
    let env = carrier(
        DOMAIN,
        "peer-alpha",
        &key(11),
        TENANT_A,
        b"tv-keys".to_vec(),
    );
    let outcome = pipeline
        .run_transport_verified(
            OperationId::new("op-tv-keys").unwrap(),
            &env,
            &ctx("peer-alpha", TENANT_A),
            bridge_claims(),
            move |_r, _c, cl| {
                *rk.lock().unwrap() = cl.author_keys().to_vec();
                Ok(())
            },
            move |input: &CommitInput<'_>| {
                *ck.lock().unwrap() = input.claims.author_keys().to_vec();
                Ok(())
            },
        )
        .unwrap();

    assert!(matches!(outcome, PipelineOutcome::Committed { .. }));
    assert_eq!(*prep_keys.lock().unwrap(), expected);
    assert_eq!(*reauth_keys.lock().unwrap(), expected);
    assert_eq!(*commit_keys.lock().unwrap(), expected);
}

//! 3-tenant isolation matrix oracle for MetaProtocolAdmission
//! (P-ING-03, issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, HookId, MemoryOperationLedger, MemoryOutboxJournal, OperationId,
    PrepareDecision, PrepareHook, PrepareInput, Reauthorizer,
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
const TENANTS: [&str; 3] = ["tenant-a", "tenant-b", "tenant-c"];

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn carrier(signer: &str, k: &SigningKey, tenant: &str, payload: Vec<u8>) -> Envelope {
    let body = Body {
        domain: META_PROTOCOL_DOMAIN.to_string(),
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

fn gate() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([META_PROTOCOL_DOMAIN.to_string()]),
        dir,
        ScopeBindingAuthorizer,
    )
}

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

struct CountingPrepare {
    id: HookId,
    calls: Arc<AtomicUsize>,
}

impl PrepareHook for CountingPrepare {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn namespace(&self) -> &str {
        "ns/meta-tenant-probe"
    }
    fn prepare(&self, _input: &PrepareInput<'_>) -> PrepareDecision {
        self.calls.fetch_add(1, Ordering::SeqCst);
        PrepareDecision::Proceed
    }
}

#[test]
fn meta_three_tenant_matrix_admits_matching_and_refuses_all_cross_tenant_pairs() {
    let alice = key(11);
    let payload = postcard::to_allocvec(&MetaRequest::List).unwrap();

    let mut admitted = 0usize;
    let mut refused = 0usize;
    for (ei, env_tenant) in TENANTS.iter().enumerate() {
        let env = carrier("alice", &alice, env_tenant, payload.clone());
        for (ci, ctx_tenant) in TENANTS.iter().enumerate() {
            let prep_calls = Arc::new(AtomicUsize::new(0));
            let mut pipeline = AdmissionPipeline::new(
                gate(),
                Arc::new(AllowReauth),
                Arc::new(MemoryOperationLedger::new()),
                Arc::new(MemoryOutboxJournal::new()),
            );
            pipeline.register_prepare(Arc::new(CountingPrepare {
                id: HookId::new("mtp").unwrap(),
                calls: prep_calls.clone(),
            }));
            let admission = MetaProtocolAdmission::new(pipeline);
            let ctx = AdmissionContext::new("alice", *ctx_tenant, "admission:write").unwrap();
            let op_id = OperationId::new(format!("meta-mt-{ei}-{ci}")).unwrap();
            let commits = AtomicUsize::new(0);

            let res = admission.admit_request(op_id, &env, &ctx, |_| {
                commits.fetch_add(1, Ordering::SeqCst);
                Ok(())
            });
            if env_tenant == ctx_tenant {
                assert!(matches!(
                    res.unwrap(),
                    MetaProtocolAdmissionOutcome::Committed { .. }
                ));
                assert_eq!(prep_calls.load(Ordering::SeqCst), 1);
                assert_eq!(commits.load(Ordering::SeqCst), 1);
                admitted += 1;
            } else {
                let err = res.unwrap_err();
                assert_eq!(err.stage(), "gate");
                assert_eq!(err.class(), "unauthorized");
                assert_eq!(prep_calls.load(Ordering::SeqCst), 0);
                assert_eq!(commits.load(Ordering::SeqCst), 0);
                refused += 1;
            }
        }
    }
    assert_eq!(admitted, 3);
    assert_eq!(refused, 6);
}

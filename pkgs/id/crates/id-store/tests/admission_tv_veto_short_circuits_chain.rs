//! Prepare veto short-circuit oracle for `AdmissionPipeline::run_transport_verified` (#10192).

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

struct VetoHook {
    id: HookId,
    prio: i32,
    veto: bool,
    trace: Arc<Mutex<Vec<String>>>,
}

impl PrepareHook for VetoHook {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn namespace(&self) -> &str {
        "ns/veto"
    }
    fn priority(&self) -> i32 {
        self.prio
    }
    fn prepare(&self, _input: &PrepareInput<'_>) -> PrepareDecision {
        self.trace.lock().unwrap().push(self.id.as_str().to_owned());
        if self.veto {
            PrepareDecision::Veto {
                reason: "blocked-by-policy".to_owned(),
            }
        } else {
            PrepareDecision::Proceed
        }
    }
}

#[test]
fn tv_prepare_veto_short_circuits_chain_and_commit() {
    let trace = Arc::new(Mutex::new(Vec::new()));
    let mut pipeline = memory_pipeline(Arc::new(AllowReauth));
    pipeline.register_prepare(Arc::new(VetoHook {
        id: HookId::new("first").unwrap(),
        prio: 20,
        veto: true,
        trace: Arc::clone(&trace),
    }));
    pipeline.register_prepare(Arc::new(VetoHook {
        id: HookId::new("second").unwrap(),
        prio: 10,
        veto: false,
        trace: Arc::clone(&trace),
    }));

    let committed = Arc::new(Mutex::new(false));
    let committed_flag = Arc::clone(&committed);
    let env = carrier(
        DOMAIN,
        "peer-alpha",
        &key(11),
        TENANT_A,
        b"tv-veto".to_vec(),
    );
    let err = pipeline
        .run_transport_verified(
            OperationId::new("op-tv-veto").unwrap(),
            &env,
            &ctx("peer-alpha", TENANT_A),
            bridge_claims(),
            |_r, _c, _cl| Ok(()),
            move |_input: &CommitInput<'_>| {
                *committed_flag.lock().unwrap() = true;
                Ok(())
            },
        )
        .unwrap_err();

    assert!(matches!(err, LifecycleRejection::PrepareVetoed { .. }));
    assert_eq!(*trace.lock().unwrap(), vec!["first"]);
    assert!(!*committed.lock().unwrap());
}

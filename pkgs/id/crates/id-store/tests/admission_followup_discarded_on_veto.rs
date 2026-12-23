//! Follow-up discard on prepare veto oracle (#10192).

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
    AdmissionClaims, AdmissionPipeline, Annotation, CommitInput, DurableEpochReauthorizer,
    FilePolicyEpochSource, HookId, LifecycleRejection, MemoryOperationLedger, MemoryOutboxJournal,
    OperationId, POLICY_EPOCH_UNREADABLE, PipelineOutcome, PolicyEpochError, PolicyEpochSource,
    PrepareDecision, PrepareHook, PrepareInput, Reauthorizer,
};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const DOMAIN: &str = "id/atlas";
const TENANT_A: &str = "tenant-a";

#[allow(dead_code)]
fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

#[allow(dead_code)]
fn signed_env(
    domain: &str,
    signer: &str,
    k: &SigningKey,
    tenant: &str,
    payload: Vec<u8>,
) -> Envelope {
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
fn gate_alice() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([DOMAIN.to_owned()]),
        dir,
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

struct QueueThenVeto {
    id: HookId,
    prio: i32,
    veto: bool,
    child_env: Envelope,
}

impl PrepareHook for QueueThenVeto {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn namespace(&self) -> &str {
        "ns/fu"
    }
    fn priority(&self) -> i32 {
        self.prio
    }
    fn prepare(&self, input: &PrepareInput<'_>) -> PrepareDecision {
        if self.veto {
            PrepareDecision::Veto {
                reason: "veto-after-queue".to_owned(),
            }
        } else {
            input.follow_ups.request(
                OperationId::new("op-never").unwrap(),
                self.child_env.clone(),
            );
            PrepareDecision::Proceed
        }
    }
}

#[test]
fn prepare_veto_returns_vetoed_error_after_earlier_follow_up_request() {
    let child_env = signed_env(DOMAIN, "alice", &key(11), TENANT_A, b"c".to_vec());
    let mut pipeline = AdmissionPipeline::new(
        gate_alice(),
        Arc::new(AllowReauth),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    pipeline.register_prepare(Arc::new(QueueThenVeto {
        id: HookId::new("a-queue").unwrap(),
        prio: 1,
        veto: false,
        child_env: child_env.clone(),
    }));
    pipeline.register_prepare(Arc::new(QueueThenVeto {
        id: HookId::new("b-veto").unwrap(),
        prio: 2,
        veto: true,
        child_env,
    }));

    let env = signed_env(DOMAIN, "alice", &key(11), TENANT_A, b"p".to_vec());
    let err = pipeline
        .run(
            OperationId::new("op-q-veto").unwrap(),
            &env,
            &ctx("alice", TENANT_A),
            |_input: &CommitInput<'_>| Ok(()),
        )
        .unwrap_err();
    assert!(matches!(err, LifecycleRejection::Vetoed { .. }));
    assert_eq!(err.stage(), "prepare");
    assert_eq!(err.class(), "vetoed");
}

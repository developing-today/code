//! PrepareHook FollowUpSink queueing oracle for MetaProtocolAdmission
//! (P-ING-03, issue #10192).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    dead_code,
    unused_imports
)]

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, Annotation, FileOperationLedger, FileOutboxJournal, HookId,
    MemoryOperationLedger, MemoryOutboxJournal, OperationId, OperationLedger, OutboxEvent,
    OutboxHook, PrepareDecision, PrepareHook, PrepareInput, Reauthorizer,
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
const TENANT_A: &str = "tenant-a";

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn carrier(signer: &str, k: &SigningKey, payload: Vec<u8>) -> Envelope {
    let body = Body {
        domain: META_PROTOCOL_DOMAIN.to_string(),
        context: TENANT_A.to_string(),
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

fn ctx() -> AdmissionContext {
    AdmissionContext::new("alice", TENANT_A, "admission:write").unwrap()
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
        _r: &AdmissionReceipt,
        _c: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        Ok(())
    }
}

struct FollowUpPrepare {
    id: HookId,
    follow_up_op: OperationId,
    follow_up_env: Envelope,
}
impl PrepareHook for FollowUpPrepare {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn namespace(&self) -> &str {
        "ns/followup"
    }
    fn prepare(&self, input: &PrepareInput<'_>) -> PrepareDecision {
        input
            .follow_ups
            .request(self.follow_up_op.clone(), self.follow_up_env.clone());
        PrepareDecision::Proceed
    }
}

#[test]
fn meta_prepare_hook_follow_up_surfaces_in_committed_outcome() {
    let alice = key(11);
    let env = carrier(
        "alice",
        &alice,
        postcard::to_allocvec(&MetaRequest::List).unwrap(),
    );
    let follow_env = carrier(
        "alice",
        &alice,
        postcard::to_allocvec(&MetaRequest::Get {
            filename: "a".to_string(),
        })
        .unwrap(),
    );
    let follow_op = OperationId::new("mp-fu-child").unwrap();

    let mut pipeline = AdmissionPipeline::new(
        gate(),
        Arc::new(AllowReauth),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    pipeline.register_prepare(Arc::new(FollowUpPrepare {
        id: HookId::new("fu-hook").unwrap(),
        follow_up_op: follow_op.clone(),
        follow_up_env: follow_env,
    }));
    let admission = MetaProtocolAdmission::new(pipeline);

    let MetaProtocolAdmissionOutcome::Committed { follow_ups, .. } = admission
        .admit_request(
            OperationId::new("mp-fu-parent").unwrap(),
            &env,
            &ctx(),
            |_| Ok(()),
        )
        .unwrap()
    else {
        panic!("expected Committed");
    };
    assert_eq!(follow_ups.len(), 1);
    assert_eq!(follow_ups[0].operation_id, follow_op);
}

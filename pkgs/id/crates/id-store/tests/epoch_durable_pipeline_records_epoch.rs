//! Committed `policy_epoch` reflection oracle for `DurableEpochReauthorizer` (#10192).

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

#[test]
fn pipeline_outcome_reflects_durable_epoch_advances() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("live-epoch");
    let writer = FilePolicyEpochSource::new(&path);
    writer.advance_to(4).unwrap();

    let reauth = DurableEpochReauthorizer::new(FilePolicyEpochSource::new(&path), AllowReauth);
    let pipeline = AdmissionPipeline::new(
        gate_alice(),
        Arc::new(reauth),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );

    let env1 = signed_env(DOMAIN, "alice", &key(11), TENANT_A, b"ep-1".to_vec());
    let out1 = pipeline
        .run(
            OperationId::new("op-ep-1").unwrap(),
            &env1,
            &ctx("alice", TENANT_A),
            |_input: &CommitInput<'_>| Ok(()),
        )
        .unwrap();
    match out1 {
        PipelineOutcome::Committed { policy_epoch, .. } => assert_eq!(policy_epoch, 4),
        PipelineOutcome::AlreadyCommitted { .. } => panic!("expected Committed"),
    }

    writer.advance_to(11).unwrap();
    let env2 = signed_env(DOMAIN, "alice", &key(11), TENANT_A, b"ep-2".to_vec());
    let out2 = pipeline
        .run(
            OperationId::new("op-ep-2").unwrap(),
            &env2,
            &ctx("alice", TENANT_A),
            |_input: &CommitInput<'_>| Ok(()),
        )
        .unwrap();
    match out2 {
        PipelineOutcome::Committed { policy_epoch, .. } => assert_eq!(policy_epoch, 11),
        PipelineOutcome::AlreadyCommitted { .. } => panic!("expected Committed"),
    }
}

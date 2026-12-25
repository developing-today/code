//! `DurableEpochReauthorizer` oracle on `AdmissionPipeline::run_transport_verified` (#10192).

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
fn tv_pipeline_records_durable_policy_epoch() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tv-epoch");
    FilePolicyEpochSource::new(&path).advance_to(19).unwrap();

    let gate = AdmissionGate::new(
        GatePolicy::admitting([DOMAIN.to_owned()]),
        StaticSignerDirectory::new(),
        ScopeBindingAuthorizer,
    );
    let reauth = DurableEpochReauthorizer::new(FilePolicyEpochSource::new(&path), AllowReauth);
    let pipeline = AdmissionPipeline::new(
        gate,
        Arc::new(reauth),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );

    let env = signed_env(DOMAIN, "peer-1", &key(11), TENANT_A, b"tv-ep".to_vec());
    let claims = AdmissionClaims::bridge("peer-1", TENANT_A, "ws", None, vec![]).unwrap();
    let outcome = pipeline
        .run_transport_verified(
            OperationId::new("op-tv-ep").unwrap(),
            &env,
            &ctx("peer-1", TENANT_A),
            claims,
            |_r, _c, _cl| Ok(()),
            |_input: &CommitInput<'_>| Ok(()),
        )
        .unwrap();
    match outcome {
        PipelineOutcome::Committed { policy_epoch, .. } => assert_eq!(policy_epoch, 19),
        PipelineOutcome::AlreadyCommitted { .. } => panic!("expected Committed"),
    }
}

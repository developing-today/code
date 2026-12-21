//! Mid-run epoch deletion refusal oracle for `DurableEpochReauthorizer` (#10192).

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
fn deleting_epoch_file_between_runs_fails_closed_on_next_commit() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("ephemeral-epoch");
    FilePolicyEpochSource::new(&path).advance_to(2).unwrap();

    let reauth = DurableEpochReauthorizer::new(FilePolicyEpochSource::new(&path), AllowReauth);
    let pipeline = AdmissionPipeline::new(
        gate_alice(),
        Arc::new(reauth),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );

    let env1 = signed_env(DOMAIN, "alice", &key(11), TENANT_A, b"before-del".to_vec());
    assert!(
        pipeline
            .run(
                OperationId::new("op-before-del").unwrap(),
                &env1,
                &ctx("alice", TENANT_A),
                |_input: &CommitInput<'_>| Ok(()),
            )
            .is_ok()
    );

    std::fs::remove_file(&path).unwrap();
    let committed = Arc::new(Mutex::new(false));
    let committed_flag = Arc::clone(&committed);
    let env2 = signed_env(DOMAIN, "alice", &key(11), TENANT_A, b"after-del".to_vec());
    let err = pipeline
        .run(
            OperationId::new("op-after-del").unwrap(),
            &env2,
            &ctx("alice", TENANT_A),
            move |_input: &CommitInput<'_>| {
                *committed_flag.lock().unwrap() = true;
                Ok(())
            },
        )
        .unwrap_err();
    assert!(matches!(
        err,
        LifecycleRejection::Reauthorization(AdmissionRejection::Policy { .. })
    ));
    assert!(!*committed.lock().unwrap());
}

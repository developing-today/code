//! Durable restart rebind refusal oracle for `AdmissionPipeline::run_transport_verified` (#10192).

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

#[test]
fn tv_durable_rebind_with_different_signer_refused_after_restart() {
    let dir = tempfile::tempdir().unwrap();
    let ledger_path = dir.path().join("ledger");
    let outbox_path = dir.path().join("outbox");
    let op_id = OperationId::new("op-tv-rebind").unwrap();

    {
        let p1 = AdmissionPipeline::new(
            tv_gate(),
            Arc::new(AllowReauth),
            Arc::new(FileOperationLedger::new(&ledger_path)),
            Arc::new(FileOutboxJournal::new(&outbox_path)),
        );
        let env1 = carrier(DOMAIN, "peer-alpha", &key(11), TENANT_A, b"first".to_vec());
        let out = p1
            .run_transport_verified(
                op_id.clone(),
                &env1,
                &ctx("peer-alpha", TENANT_A),
                bridge_claims(),
                |_r, _c, _cl| Ok(()),
                |_input: &CommitInput<'_>| Ok(()),
            )
            .unwrap();
        assert!(matches!(out, PipelineOutcome::Committed { .. }));
    }

    let p2 = AdmissionPipeline::new(
        tv_gate(),
        Arc::new(AllowReauth),
        Arc::new(FileOperationLedger::new(&ledger_path)),
        Arc::new(FileOutboxJournal::new(&outbox_path)),
    );
    let env2 = carrier(DOMAIN, "peer-beta", &key(22), TENANT_A, b"second".to_vec());
    let err = p2
        .run_transport_verified(
            op_id,
            &env2,
            &ctx("peer-beta", TENANT_A),
            bridge_claims(),
            |_r, _c, _cl| Ok(()),
            |_input: &CommitInput<'_>| Ok(()),
        )
        .unwrap_err();
    assert!(matches!(err, LifecycleRejection::Replay { .. }));
}

//! ABI.md drift-audit note (2027-01-01): pure Rust host-side integration test.
//! Verifies `MetaProtocolAdmission` multi-signer directory isolation only;
//! defines no `wasm32` `web_*` exports, `plaza_*` guest ABI v1 symbols, or
//! `roc_init`/`roc_update`/`roc_view` native stdio callbacks.
//! Multi-signer directory isolation oracle for MetaProtocolAdmission
//! (P-ING-03, issue #10192).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    dead_code,
    unused_imports
)]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, HookId, MemoryOperationLedger, MemoryOutboxJournal, OperationId,
    OutboxEvent, OutboxHook, PrepareDecision, PrepareHook, PrepareInput, Reauthorizer,
};
use id::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, EnvelopeId, PayloadId, SUITE_ED25519};
use id_sync::protocol::{
    META_PROTOCOL_DOMAIN, MetaProtocolAdmission, MetaProtocolAdmissionOutcome, MetaRequest,
};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const TENANT_A: &str = "tenant-a";

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn carrier_with_pred(
    signer: &str,
    k: &SigningKey,
    predecessor: Option<EnvelopeId>,
    payload: Vec<u8>,
) -> Envelope {
    let body = Body {
        domain: META_PROTOCOL_DOMAIN.to_string(),
        context: TENANT_A.to_string(),
        subject: None,
        graph: None,
        predecessor,
        signer_id: signer.to_string(),
        key: k.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_string(),
        payload_id: PayloadId::of(RAW, &payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    Envelope::sign(body, payload, k).unwrap()
}

fn carrier(signer: &str, k: &SigningKey, payload: Vec<u8>) -> Envelope {
    carrier_with_pred(signer, k, None, payload)
}

fn ctx(principal: &str) -> AdmissionContext {
    AdmissionContext::new(principal, TENANT_A, "admission:write").unwrap()
}

fn gate_multi() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    dir.register("bob", key(22).verifying_key().to_bytes());
    dir.register("carol", key(33).verifying_key().to_bytes());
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

struct ToggleOutbox {
    id: HookId,
    fail: Arc<AtomicBool>,
    delivered: Arc<AtomicUsize>,
}
impl OutboxHook for ToggleOutbox {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn deliver(&self, _event: &OutboxEvent) -> Result<(), String> {
        if self.fail.load(Ordering::SeqCst) {
            Err("transient-err".to_string())
        } else {
            self.delivered.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    }
}

#[test]
fn meta_multi_signer_directory_admits_matching_and_refuses_cross_signer() {
    let pipeline = AdmissionPipeline::new(
        gate_multi(),
        Arc::new(AllowReauth),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    let admission = MetaProtocolAdmission::new(pipeline);
    let signers = [("alice", key(11)), ("bob", key(22)), ("carol", key(33))];
    let payload = postcard::to_allocvec(&MetaRequest::List).unwrap();

    for (idx, (name, sk)) in signers.iter().enumerate() {
        let env = carrier(name, sk, payload.clone());
        for (cidx, (cname, _)) in signers.iter().enumerate() {
            let res = admission.admit_request(
                OperationId::new(format!("mp-ms-{idx}-{cidx}")).unwrap(),
                &env,
                &ctx(cname),
                |_| Ok(()),
            );
            if name == cname {
                assert!(matches!(
                    res.unwrap(),
                    MetaProtocolAdmissionOutcome::Committed { .. }
                ));
            } else {
                let err = res.unwrap_err();
                assert_eq!(err.stage(), "gate");
                assert_eq!(err.class(), "signer_binding");
            }
        }
    }
}

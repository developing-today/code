//! Durable FileOutboxJournal retry-after-restart oracle for MetaProtocolAdmission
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

fn default_policy_gate() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    AdmissionGate::new(GatePolicy::default(), dir, ScopeBindingAuthorizer)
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
            Err("outbox unavailable".to_string())
        } else {
            self.delivered.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    }
}

fn build(dir: &Path, fail: Arc<AtomicBool>, delivered: Arc<AtomicUsize>) -> MetaProtocolAdmission {
    let mut pipeline = AdmissionPipeline::new(
        gate(),
        Arc::new(AllowReauth),
        Arc::new(FileOperationLedger::new(dir.join("ledger"))),
        Arc::new(FileOutboxJournal::new(dir.join("outbox"))),
    );
    pipeline.register_outbox(Arc::new(ToggleOutbox {
        id: HookId::new("dur-ob").unwrap(),
        fail,
        delivered,
    }));
    MetaProtocolAdmission::new(pipeline)
}

#[test]
fn meta_durable_pending_outbox_recovers_after_restart() {
    let dir = tempfile::tempdir().unwrap();
    let fail = Arc::new(AtomicBool::new(true));
    let delivered = Arc::new(AtomicUsize::new(0));
    let alice = key(11);
    let env = carrier(
        "alice",
        &alice,
        postcard::to_allocvec(&MetaRequest::List).unwrap(),
    );

    {
        let admission = build(dir.path(), fail.clone(), delivered.clone());
        let MetaProtocolAdmissionOutcome::Committed { pending_outbox, .. } = admission
            .admit_request(OperationId::new("mp-dob-1").unwrap(), &env, &ctx(), |_| {
                Ok(())
            })
            .unwrap()
        else {
            panic!("expected Committed");
        };
        assert_eq!(pending_outbox.len(), 1);
        assert_eq!(delivered.load(Ordering::SeqCst), 0);
    }

    fail.store(false, Ordering::SeqCst);
    {
        let restarted = build(dir.path(), fail.clone(), delivered.clone());
        assert!(restarted.pipeline().retry_outbox().unwrap().is_empty());
        assert_eq!(delivered.load(Ordering::SeqCst), 1);
    }

    {
        let third = build(dir.path(), fail, delivered.clone());
        assert!(third.pipeline().retry_outbox().unwrap().is_empty());
        assert_eq!(delivered.load(Ordering::SeqCst), 1);
    }
}

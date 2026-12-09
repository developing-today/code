//! Durable partial outbox delivery and cross-restart selective retry oracle for MetaProtocolAdmission
//! (P-ING-03, issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, FileOperationLedger, FileOutboxJournal, HookId, OperationId, OutboxEvent,
    OutboxHook, Reauthorizer,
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

fn ctx(principal: &str) -> AdmissionContext {
    AdmissionContext::new(principal, TENANT_A, "admission:write").unwrap()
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
        5
    }
    fn reauthorize(
        &self,
        _receipt: &AdmissionReceipt,
        _context: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        Ok(())
    }
}

struct CountingOutbox {
    id: HookId,
    fail: Arc<AtomicBool>,
    delivered: Arc<AtomicUsize>,
}

impl OutboxHook for CountingOutbox {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn deliver(&self, _event: &OutboxEvent) -> Result<(), String> {
        if self.fail.load(Ordering::SeqCst) {
            Err("downstream-unavailable".to_string())
        } else {
            self.delivered.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    }
}

fn build_durable_with_hooks(
    dir: &Path,
    h1_count: Arc<AtomicUsize>,
    h2_count: Arc<AtomicUsize>,
    h2_fail: Arc<AtomicBool>,
) -> MetaProtocolAdmission {
    let mut pipeline = AdmissionPipeline::new(
        gate(),
        Arc::new(AllowReauth),
        Arc::new(FileOperationLedger::new(dir.join("admission-ledger"))),
        Arc::new(FileOutboxJournal::new(dir.join("admission-outbox"))),
    );
    pipeline.register_outbox(Arc::new(CountingOutbox {
        id: HookId::new("meta-ob-1").unwrap(),
        fail: Arc::new(AtomicBool::new(false)),
        delivered: h1_count,
    }));
    pipeline.register_outbox(Arc::new(CountingOutbox {
        id: HookId::new("meta-ob-2").unwrap(),
        fail: h2_fail,
        delivered: h2_count,
    }));
    MetaProtocolAdmission::new(pipeline)
}

#[test]
fn durable_meta_outbox_retries_only_pending_hook_across_restart() {
    let dir = tempfile::tempdir().unwrap();
    let alice = key(11);
    let env = carrier(
        "alice",
        &alice,
        postcard::to_allocvec(&MetaRequest::List).unwrap(),
    );

    let h1_count = Arc::new(AtomicUsize::new(0));
    let h2_count = Arc::new(AtomicUsize::new(0));
    let h2_fail = Arc::new(AtomicBool::new(true));

    {
        let admission = build_durable_with_hooks(
            dir.path(),
            h1_count.clone(),
            h2_count.clone(),
            h2_fail.clone(),
        );
        let outcome = admission
            .admit_request(
                OperationId::new("meta-ob-op-1").unwrap(),
                &env,
                &ctx("alice"),
                |_| Ok(()),
            )
            .unwrap();
        let MetaProtocolAdmissionOutcome::Committed { pending_outbox, .. } = outcome else {
            panic!("expected Committed");
        };
        assert_eq!(pending_outbox, vec![HookId::new("meta-ob-2").unwrap()]);
        assert_eq!(h1_count.load(Ordering::SeqCst), 1);
        assert_eq!(h2_count.load(Ordering::SeqCst), 0);
    }

    h2_fail.store(false, Ordering::SeqCst);
    {
        let restarted = build_durable_with_hooks(
            dir.path(),
            h1_count.clone(),
            h2_count.clone(),
            h2_fail,
        );
        assert!(restarted.pipeline().retry_outbox().unwrap().is_empty());
        assert_eq!(h1_count.load(Ordering::SeqCst), 1);
        assert_eq!(h2_count.load(Ordering::SeqCst), 1);

        // Clean retry_outbox after full delivery is an idempotent no-op.
        assert!(restarted.pipeline().retry_outbox().unwrap().is_empty());
        assert_eq!(h1_count.load(Ordering::SeqCst), 1);
        assert_eq!(h2_count.load(Ordering::SeqCst), 1);
    }
}

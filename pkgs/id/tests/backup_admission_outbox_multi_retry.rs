//! Multi-attempt OutboxHook retry convergence oracle for BackupAdmission
//! (P-ING-06, issue #10192).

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
    OutboxHook, OutboxJournal, PrepareDecision, PrepareHook, PrepareInput, Reauthorizer,
};
use id::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id::backup::{
    BACKUP_DELETE_DOMAIN, BACKUP_UPLOAD_DOMAIN, BackupAdmission, BackupAdmissionOutcome,
    BackupStore, create_backup, sign_upload,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const TENANT_A: &str = "tenant-a";
const PASSPHRASE: &[u8] = b"correct horse battery staple";

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn valid_backup_blob(seed: u8) -> Vec<u8> {
    create_backup(PASSPHRASE, &[seed; 32]).unwrap().envelope
}

fn carrier_envelope(
    domain: &str,
    signer_id: &str,
    seed: u8,
    tenant: &str,
    payload: Vec<u8>,
) -> Envelope {
    let key = signing_key(seed);
    let body = Body {
        domain: domain.to_string(),
        context: tenant.to_string(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: signer_id.to_string(),
        key: key.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_string(),
        payload_id: PayloadId::of(RAW, &payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    Envelope::sign(body, payload, &key).unwrap()
}

fn context(principal: &str, tenant: &str) -> AdmissionContext {
    AdmissionContext::new(principal, tenant, "admission:write").unwrap()
}

fn op(id: &str) -> OperationId {
    OperationId::new(id).unwrap()
}

fn gate_with_policy(policy: GatePolicy) -> AdmissionGate {
    let mut directory = StaticSignerDirectory::new();
    directory.register("alice", signing_key(11).verifying_key().to_bytes());
    directory.register("bob", signing_key(22).verifying_key().to_bytes());
    AdmissionGate::new(policy, directory, ScopeBindingAuthorizer)
}

fn gate() -> AdmissionGate {
    gate_with_policy(GatePolicy::admitting([
        BACKUP_UPLOAD_DOMAIN.to_string(),
        BACKUP_DELETE_DOMAIN.to_string(),
    ]))
}

struct AllowReauth {
    calls: Arc<AtomicUsize>,
    deny: Arc<AtomicBool>,
}

impl AllowReauth {
    fn allowing() -> Arc<Self> {
        Arc::new(Self {
            calls: Arc::new(AtomicUsize::new(0)),
            deny: Arc::new(AtomicBool::new(false)),
        })
    }
}

impl Reauthorizer for AllowReauth {
    fn policy_epoch(&self) -> u64 {
        3
    }

    fn reauthorize(
        &self,
        _receipt: &AdmissionReceipt,
        _context: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if self.deny.load(Ordering::SeqCst) {
            Err(AdmissionRejection::Policy {
                problem: "revoked at policy epoch".to_string(),
            })
        } else {
            Ok(())
        }
    }
}

struct CountingOutbox {
    id: HookId,
    fail_until: usize,
    attempts: Arc<AtomicUsize>,
}

impl OutboxHook for CountingOutbox {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn deliver(&self, _event: &OutboxEvent) -> Result<(), String> {
        let n = self.attempts.fetch_add(1, Ordering::SeqCst) + 1;
        if n <= self.fail_until {
            Err(format!("attempt {n} failed"))
        } else {
            Ok(())
        }
    }
}

#[test]
fn outbox_retry_converges_after_multiple_transient_failures() {
    let attempts = Arc::new(AtomicUsize::new(0));
    let journal = Arc::new(MemoryOutboxJournal::new());
    let mut pipeline = AdmissionPipeline::new(
        gate(),
        AllowReauth::allowing(),
        Arc::new(MemoryOperationLedger::new()),
        journal.clone(),
    );
    pipeline.register_outbox(Arc::new(CountingOutbox {
        id: HookId::new("flaky").unwrap(),
        fail_until: 2,
        attempts: attempts.clone(),
    }));
    let mut store = BackupStore::new();
    let admission = BackupAdmission::new(pipeline);
    let alice_key = signing_key(11);
    let alice_pub = alice_key.verifying_key().to_bytes();
    let blob = valid_backup_blob(11);
    let sig = sign_upload(&alice_key, &blob, 1).unwrap();
    let env = carrier_envelope(BACKUP_UPLOAD_DOMAIN, "alice", 11, TENANT_A, blob);
    let res = admission
        .admit_upload(
            &mut store,
            op("op-multi-retry"),
            &env,
            &alice_pub,
            1,
            &sig,
            &context("alice", TENANT_A),
            1000,
        )
        .unwrap();
    assert!(
        matches!(res, BackupAdmissionOutcome::Committed { ref pending_outbox, .. } if pending_outbox.len() == 1)
    );
    assert_eq!(attempts.load(Ordering::SeqCst), 1);

    let still_pending = admission.pipeline().retry_outbox().unwrap();
    assert_eq!(still_pending.len(), 1);
    assert_eq!(attempts.load(Ordering::SeqCst), 2);

    let drained = admission.pipeline().retry_outbox().unwrap();
    assert!(drained.is_empty());
    assert_eq!(attempts.load(Ordering::SeqCst), 3);
    assert!(journal.pending().unwrap().is_empty());
}

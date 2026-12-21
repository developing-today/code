//! Durable FileOutboxJournal retry after restart oracle for BackupAdmission::admit_delete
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
    BackupStore, create_backup, delete_message, key_hash, sign_delete, sign_upload,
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
    directory.register("carol", signing_key(33).verifying_key().to_bytes());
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

fn seed_upload(store: &mut BackupStore, signer_id: &str, seed: u8, op_id: &str) {
    let key = signing_key(seed);
    let pub_key = key.verifying_key().to_bytes();
    let blob = valid_backup_blob(seed);
    let sig = sign_upload(&key, &blob, 1).unwrap();
    let env = carrier_envelope(BACKUP_UPLOAD_DOMAIN, signer_id, seed, TENANT_A, blob);
    let setup = BackupAdmission::new(AdmissionPipeline::new(
        gate(),
        AllowReauth::allowing(),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    ));
    let out = setup
        .admit_upload(
            store,
            op(op_id),
            &env,
            &pub_key,
            1,
            &sig,
            &context(signer_id, TENANT_A),
            500,
        )
        .unwrap();
    assert!(matches!(out, BackupAdmissionOutcome::Committed { .. }));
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
            Err("down".to_string())
        } else {
            self.delivered.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    }
}

#[test]
fn durable_outbox_journal_retries_cleanly_after_restart() {
    let dir = std::env::temp_dir().join(format!(
        "id-b22-id-backup-del-durable-outbox-retry-restart-10192-v1-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let ledger_dir = dir.join("ledger");
    let outbox_dir = dir.join("outbox");

    let fail = Arc::new(AtomicBool::new(true));
    let delivered = Arc::new(AtomicUsize::new(0));
    let mut store = BackupStore::new();
    seed_upload(&mut store, "alice", 11, "seed-up-alice");
    let alice_key = signing_key(11);
    let alice_pub = alice_key.verifying_key().to_bytes();
    let del_payload = delete_message(&key_hash(&alice_pub), 1);
    let sig = sign_delete(&alice_key, 1);
    let env = carrier_envelope(BACKUP_DELETE_DOMAIN, "alice", 11, TENANT_A, del_payload);

    {
        let mut pipeline = AdmissionPipeline::new(
            gate(),
            AllowReauth::allowing(),
            Arc::new(FileOperationLedger::new(&ledger_dir)),
            Arc::new(FileOutboxJournal::new(&outbox_dir)),
        );
        pipeline.register_outbox(Arc::new(ToggleOutbox {
            id: HookId::new("durable-hook").unwrap(),
            fail: fail.clone(),
            delivered: delivered.clone(),
        }));
        let admission = BackupAdmission::new(pipeline);
        let res = admission
            .admit_delete(
                &mut store,
                op("op-durable-outbox"),
                &env,
                &alice_pub,
                1,
                &sig,
                &context("alice", TENANT_A),
            )
            .unwrap();
        assert!(
            matches!(res, BackupAdmissionOutcome::Committed { ref pending_outbox, .. } if pending_outbox.len() == 1)
        );
    }
    assert_eq!(delivered.load(Ordering::SeqCst), 0);

    fail.store(false, Ordering::SeqCst);
    let journal2 = Arc::new(FileOutboxJournal::new(&outbox_dir));
    assert_eq!(journal2.pending().unwrap().len(), 1);
    let mut pipeline2 = AdmissionPipeline::new(
        gate(),
        AllowReauth::allowing(),
        Arc::new(FileOperationLedger::new(&ledger_dir)),
        journal2.clone(),
    );
    pipeline2.register_outbox(Arc::new(ToggleOutbox {
        id: HookId::new("durable-hook").unwrap(),
        fail: fail.clone(),
        delivered: delivered.clone(),
    }));
    let admission2 = BackupAdmission::new(pipeline2);
    let remaining = admission2.pipeline().retry_outbox().unwrap();
    assert!(remaining.is_empty());
    assert_eq!(delivered.load(Ordering::SeqCst), 1);
    assert!(journal2.pending().unwrap().is_empty());

    let _ = std::fs::remove_dir_all(&dir);
}

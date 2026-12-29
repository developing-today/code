//! Three-hook partial OutboxHook failure isolation oracle for BackupAdmission::admit_delete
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

struct FlakyOutbox {
    id: HookId,
    prio: i32,
    fail: bool,
    delivered: Arc<Mutex<Vec<String>>>,
}

impl OutboxHook for FlakyOutbox {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn priority(&self) -> i32 {
        self.prio
    }
    fn deliver(&self, _event: &OutboxEvent) -> Result<(), String> {
        if self.fail {
            Err(format!("transient failure in {}", self.id.as_str()))
        } else {
            self.delivered
                .lock()
                .unwrap()
                .push(self.id.as_str().to_string());
            Ok(())
        }
    }
}

#[test]
fn middle_outbox_hook_failure_leaves_only_middle_pending() {
    let delivered = Arc::new(Mutex::new(Vec::new()));
    let mut pipeline = AdmissionPipeline::new(
        gate(),
        AllowReauth::allowing(),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    for (id, prio, fail) in [("h1", 1, false), ("h2", 2, true), ("h3", 3, false)] {
        pipeline.register_outbox(Arc::new(FlakyOutbox {
            id: HookId::new(id).unwrap(),
            prio,
            fail,
            delivered: delivered.clone(),
        }));
    }
    let mut store = BackupStore::new();
    let admission = BackupAdmission::new(pipeline);
    seed_upload(&mut store, "alice", 11, "seed-up-alice");
    let alice_key = signing_key(11);
    let alice_pub = alice_key.verifying_key().to_bytes();
    let del_payload = delete_message(&key_hash(&alice_pub), 1);
    let sig = sign_delete(&alice_key, 1);
    let env = carrier_envelope(BACKUP_DELETE_DOMAIN, "alice", 11, TENANT_A, del_payload);
    let res = admission
        .admit_delete(
            &mut store,
            op("op-partial-outbox"),
            &env,
            &alice_pub,
            1,
            &sig,
            &context("alice", TENANT_A),
        )
        .unwrap();
    match res {
        BackupAdmissionOutcome::Committed { pending_outbox, .. } => {
            let pending: Vec<&str> = pending_outbox.iter().map(HookId::as_str).collect();
            assert_eq!(pending, vec!["h2"]);
        }
        BackupAdmissionOutcome::AlreadyCommitted { .. } => panic!("expected fresh commit"),
    }
    assert_eq!(*delivered.lock().unwrap(), vec!["h1", "h3"]);
    assert!(store.record(&alice_pub).is_none());
    assert!(store.tombstone(&alice_pub).is_some());
}

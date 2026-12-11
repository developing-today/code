//! Multi-hook prepare ordering, veto, and outbox retry oracles for
//! `BackupAdmission` (P-ING-06, issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, HookId, MemoryOperationLedger, MemoryOutboxJournal, OperationId,
    OutboxEvent, OutboxHook, PrepareDecision, PrepareHook, PrepareInput, Reauthorizer,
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

struct AlwaysOk;
impl Reauthorizer for AlwaysOk {
    fn policy_epoch(&self) -> u64 {
        2
    }
    fn reauthorize(
        &self,
        _receipt: &AdmissionReceipt,
        _context: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        Ok(())
    }
}

struct OrderPrepare {
    id: HookId,
    order: Arc<Mutex<Vec<String>>>,
}

impl PrepareHook for OrderPrepare {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn namespace(&self) -> &str {
        "ns/order"
    }
    fn prepare(&self, _input: &PrepareInput<'_>) -> PrepareDecision {
        self.order
            .lock()
            .unwrap()
            .push(self.id.as_str().to_string());
        PrepareDecision::Proceed
    }
}

struct VetoPrepare {
    id: HookId,
}

impl PrepareHook for VetoPrepare {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn namespace(&self) -> &str {
        "ns/veto"
    }
    fn prepare(&self, _input: &PrepareInput<'_>) -> PrepareDecision {
        PrepareDecision::Veto {
            reason: "backup vetoed".to_string(),
        }
    }
}

struct FlakyOutbox {
    id: HookId,
    fail: Arc<AtomicBool>,
    deliveries: Arc<AtomicUsize>,
}

impl OutboxHook for FlakyOutbox {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn deliver(&self, _event: &OutboxEvent) -> Result<(), String> {
        if self.fail.load(Ordering::SeqCst) {
            Err("transient failure".to_string())
        } else {
            self.deliveries.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    }
}

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn gate() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([
            BACKUP_UPLOAD_DOMAIN.to_string(),
            BACKUP_DELETE_DOMAIN.to_string(),
        ]),
        dir,
        ScopeBindingAuthorizer,
    )
}

fn ctx() -> AdmissionContext {
    AdmissionContext::new("alice", TENANT_A, "admission:write").unwrap()
}

fn carrier(domain: &str, k: &SigningKey, payload: Vec<u8>) -> Envelope {
    let body = Body {
        domain: domain.to_string(),
        context: TENANT_A.to_string(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: "alice".to_string(),
        key: k.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_string(),
        payload_id: PayloadId::of(RAW, &payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    Envelope::sign(body, payload, k).unwrap()
}

#[test]
fn backup_hooks_order_deterministically_and_outbox_retries_after_commit() {
    let order = Arc::new(Mutex::new(Vec::new()));
    let fail = Arc::new(AtomicBool::new(true));
    let deliveries = Arc::new(AtomicUsize::new(0));

    let mut pipeline = AdmissionPipeline::new(
        gate(),
        Arc::new(AlwaysOk),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    pipeline.register_prepare(Arc::new(OrderPrepare {
        id: HookId::new("b").unwrap(),
        order: order.clone(),
    }));
    pipeline.register_prepare(Arc::new(OrderPrepare {
        id: HookId::new("a").unwrap(),
        order: order.clone(),
    }));
    pipeline.register_outbox(Arc::new(FlakyOutbox {
        id: HookId::new("notify").unwrap(),
        fail: fail.clone(),
        deliveries: deliveries.clone(),
    }));

    let adm = BackupAdmission::new(pipeline);
    let mut store = BackupStore::new();
    let alice = key(11);
    let alice_pub = alice.verifying_key().to_bytes();
    let blob = create_backup(PASSPHRASE, &[11; 32]).unwrap().envelope;
    let sig = sign_upload(&alice, &blob, 1).unwrap();
    let env = carrier(BACKUP_UPLOAD_DOMAIN, &alice, blob);

    let out = adm
        .admit_upload(
            &mut store,
            OperationId::new("op-bh-1").unwrap(),
            &env,
            &alice_pub,
            1,
            &sig,
            &ctx(),
            1000,
        )
        .unwrap();
    let BackupAdmissionOutcome::Committed { pending_outbox, .. } = out else {
        panic!("expected Committed");
    };
    assert_eq!(*order.lock().unwrap(), ["a", "b"]);
    assert_eq!(pending_outbox.len(), 1);
    assert!(store.record(&alice_pub).is_some());

    fail.store(false, Ordering::SeqCst);
    assert!(adm.pipeline().retry_outbox().unwrap().is_empty());
    assert_eq!(deliveries.load(Ordering::SeqCst), 1);
}

#[test]
fn prepare_veto_blocks_both_upload_and_delete_without_mutating_store() {
    let mut pipeline = AdmissionPipeline::new(
        gate(),
        Arc::new(AlwaysOk),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    pipeline.register_prepare(Arc::new(VetoPrepare {
        id: HookId::new("veto").unwrap(),
    }));
    let adm = BackupAdmission::new(pipeline);
    let mut store = BackupStore::new();
    let alice = key(11);
    let alice_pub = alice.verifying_key().to_bytes();
    let blob = create_backup(PASSPHRASE, &[11; 32]).unwrap().envelope;
    let sig = sign_upload(&alice, &blob, 1).unwrap();
    let env = carrier(BACKUP_UPLOAD_DOMAIN, &alice, blob.clone());

    let err = adm
        .admit_upload(
            &mut store,
            OperationId::new("op-bh-veto-up").unwrap(),
            &env,
            &alice_pub,
            1,
            &sig,
            &ctx(),
            1000,
        )
        .unwrap_err();
    assert_eq!(err.stage(), "prepare");
    assert!(store.record(&alice_pub).is_none());

    // Seed through a separate non-vetoing admission pipeline. External
    // integration tests cannot and must not call BackupStore's private
    // mutation primitive directly.
    let seed_admission = BackupAdmission::new(AdmissionPipeline::new(
        gate(),
        Arc::new(AlwaysOk),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    ));
    seed_admission
        .admit_upload(
            &mut store,
            OperationId::new("op-bh-seed-up").unwrap(),
            &env,
            &alice_pub,
            1,
            &sig,
            &ctx(),
            1000,
        )
        .unwrap();
    let del_payload = delete_message(&key_hash(&alice_pub), 1);
    let del_sig = sign_delete(&alice, 1);
    let del_env = carrier(BACKUP_DELETE_DOMAIN, &alice, del_payload);
    let err2 = adm
        .admit_delete(
            &mut store,
            OperationId::new("op-bh-veto-del").unwrap(),
            &del_env,
            &alice_pub,
            1,
            &del_sig,
            &ctx(),
        )
        .unwrap_err();
    assert_eq!(err2.stage(), "prepare");
    assert!(store.record(&alice_pub).is_some());
    assert!(store.tombstone(&alice_pub).is_none());
}

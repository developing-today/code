//! Full upload -> overwrite -> delete -> tombstone -> recreate -> purge
//! lifecycle matrix through `BackupAdmission` (P-ING-06, issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, HookId, MemoryOperationLedger, MemoryOutboxJournal, OperationId,
    OutboxEvent, OutboxHook, Reauthorizer,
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

struct CountingOutbox {
    id: HookId,
    count: Arc<AtomicUsize>,
}

impl OutboxHook for CountingOutbox {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn deliver(&self, _event: &OutboxEvent) -> Result<(), String> {
        self.count.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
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

fn ctx() -> AdmissionContext {
    AdmissionContext::new("alice", TENANT_A, "admission:write").unwrap()
}

fn op(id: &str) -> OperationId {
    OperationId::new(id).unwrap()
}

#[test]
fn full_backup_lifecycle_enforces_tombstone_and_purge_invariants() {
    let mut dir = StaticSignerDirectory::new();
    let alice = key(11);
    let alice_pub = alice.verifying_key().to_bytes();
    dir.register("alice", alice_pub);
    let gate = AdmissionGate::new(
        GatePolicy::admitting([
            BACKUP_UPLOAD_DOMAIN.to_string(),
            BACKUP_DELETE_DOMAIN.to_string(),
        ]),
        dir,
        ScopeBindingAuthorizer,
    );
    let outbox_count = Arc::new(AtomicUsize::new(0));
    let mut pipeline = AdmissionPipeline::new(
        gate,
        Arc::new(AlwaysOk),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    pipeline.register_outbox(Arc::new(CountingOutbox {
        id: HookId::new("audit").unwrap(),
        count: outbox_count.clone(),
    }));
    let adm = BackupAdmission::new(pipeline);
    let mut store = BackupStore::new();
    let blob = create_backup(PASSPHRASE, &[11; 32]).unwrap().envelope;

    // 1. Upload epoch 1
    let sig1 = sign_upload(&alice, &blob, 1).unwrap();
    let env1 = carrier(BACKUP_UPLOAD_DOMAIN, &alice, blob.clone());
    assert!(matches!(
        adm.admit_upload(
            &mut store,
            op("op-1"),
            &env1,
            &alice_pub,
            1,
            &sig1,
            &ctx(),
            100
        )
        .unwrap(),
        BackupAdmissionOutcome::Committed { .. }
    ));

    // 2. Overwrite epoch 2
    let sig2 = sign_upload(&alice, &blob, 2).unwrap();
    let env2 = carrier(BACKUP_UPLOAD_DOMAIN, &alice, blob.clone());
    assert!(matches!(
        adm.admit_upload(
            &mut store,
            op("op-2"),
            &env2,
            &alice_pub,
            2,
            &sig2,
            &ctx(),
            200
        )
        .unwrap(),
        BackupAdmissionOutcome::Committed { .. }
    ));
    assert_eq!(store.record(&alice_pub).unwrap().epoch(), 2);

    // 3. Delete epoch 2 -> tombstone
    let del2 = carrier(
        BACKUP_DELETE_DOMAIN,
        &alice,
        delete_message(&key_hash(&alice_pub), 2),
    );
    let del2_sig = sign_delete(&alice, 2);
    assert!(matches!(
        adm.admit_delete(
            &mut store,
            op("op-del-2"),
            &del2,
            &alice_pub,
            2,
            &del2_sig,
            &ctx()
        )
        .unwrap(),
        BackupAdmissionOutcome::Committed { .. }
    ));
    assert!(store.tombstone(&alice_pub).is_some());
    assert_eq!(outbox_count.load(Ordering::SeqCst), 3);

    // 4. Replay of epoch 2 upload under fresh op fails at commit (Tombstoned); no outbox fire.
    let err = adm
        .admit_upload(
            &mut store,
            op("op-2-replay"),
            &env2,
            &alice_pub,
            2,
            &sig2,
            &ctx(),
            300,
        )
        .unwrap_err();
    assert_eq!(err.stage(), "commit");
    assert_eq!(outbox_count.load(Ordering::SeqCst), 3);

    // 5. Higher epoch 3 recreates backup; then delete epoch 3 & purge tombstone.
    let sig3 = sign_upload(&alice, &blob, 3).unwrap();
    let env3 = carrier(BACKUP_UPLOAD_DOMAIN, &alice, blob.clone());
    assert!(matches!(
        adm.admit_upload(
            &mut store,
            op("op-3"),
            &env3,
            &alice_pub,
            3,
            &sig3,
            &ctx(),
            400
        )
        .unwrap(),
        BackupAdmissionOutcome::Committed { .. }
    ));
    let del3 = carrier(
        BACKUP_DELETE_DOMAIN,
        &alice,
        delete_message(&key_hash(&alice_pub), 3),
    );
    let del3_sig = sign_delete(&alice, 3);
    adm.admit_delete(
        &mut store,
        op("op-del-3"),
        &del3,
        &alice_pub,
        3,
        &del3_sig,
        &ctx(),
    )
    .unwrap();
    assert!(store.purge_tombstone(&alice_pub));
    assert_eq!(outbox_count.load(Ordering::SeqCst), 5);

    // 6. After purge, even epoch 4 upload is refused at commit (Purged) with no outbox fire.
    let sig4 = sign_upload(&alice, &blob, 4).unwrap();
    let env4 = carrier(BACKUP_UPLOAD_DOMAIN, &alice, blob);
    let purged_err = adm
        .admit_upload(
            &mut store,
            op("op-4"),
            &env4,
            &alice_pub,
            4,
            &sig4,
            &ctx(),
            500,
        )
        .unwrap_err();
    assert_eq!(purged_err.stage(), "commit");
    assert_eq!(outbox_count.load(Ordering::SeqCst), 5);
}

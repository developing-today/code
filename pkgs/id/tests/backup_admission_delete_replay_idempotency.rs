#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, MemoryOperationLedger, MemoryOutboxJournal, OperationId, OperationLedger,
    Reauthorizer,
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
const PASSPHRASE: &str = "batch7-backup-passphrase";

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn carrier(domain: &str, signer: &str, k: &SigningKey, tenant: &str, payload: Vec<u8>) -> Envelope {
    let body = Body {
        domain: domain.to_string(),
        context: tenant.to_string(),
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

fn ctx(principal: &str, tenant: &str) -> AdmissionContext {
    AdmissionContext::new(principal, tenant, "admission:write").unwrap()
}

fn op(id: &str) -> OperationId {
    OperationId::new(id).unwrap()
}

fn gate_alice() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(51).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([
            BACKUP_UPLOAD_DOMAIN.to_string(),
            BACKUP_DELETE_DOMAIN.to_string(),
        ]),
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
        _receipt: &AdmissionReceipt,
        _context: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        Ok(())
    }
}

#[test]
fn backup_admission_delete_replays_idempotently_five_times() {
    let mut store = BackupStore::new();
    let pipeline = AdmissionPipeline::new(
        gate_alice(),
        Arc::new(AllowReauth),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    let admission = BackupAdmission::new(pipeline);

    let alice = key(51);
    let alice_pub = alice.verifying_key().to_bytes();
    let blob = create_backup(PASSPHRASE.as_bytes(), &alice.to_bytes())
        .unwrap()
        .envelope;
    let kh = key_hash(&alice_pub);
    let upload_sig = sign_upload(&alice, &blob, 1).unwrap();
    let up_env = carrier(BACKUP_UPLOAD_DOMAIN, "alice", &alice, TENANT_A, blob);
    let _ = admission
        .admit_upload(
            &mut store,
            op("bk-del-idem-up"),
            &up_env,
            &alice_pub,
            1,
            &upload_sig,
            &ctx("alice", TENANT_A),
            1000,
        )
        .unwrap();

    let del_msg = delete_message(&kh, 1);
    let del_sig = sign_delete(&alice, 1);
    let del_env = carrier(BACKUP_DELETE_DOMAIN, "alice", &alice, TENANT_A, del_msg);

    let first = admission
        .admit_delete(
            &mut store,
            op("bk-del-idem"),
            &del_env,
            &alice_pub,
            1,
            &del_sig,
            &ctx("alice", TENANT_A),
        )
        .unwrap();
    assert!(matches!(first, BackupAdmissionOutcome::Committed { .. }));
    assert!(store.record(&alice_pub).is_none());

    for _ in 0..5 {
        let replay = admission
            .admit_delete(
                &mut store,
                op("bk-del-idem"),
                &del_env,
                &alice_pub,
                1,
                &del_sig,
                &ctx("alice", TENANT_A),
            )
            .unwrap();
        assert!(matches!(
            replay,
            BackupAdmissionOutcome::AlreadyCommitted { .. }
        ));
    }
}

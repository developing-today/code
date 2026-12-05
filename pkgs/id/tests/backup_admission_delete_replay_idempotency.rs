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
    let tmp = tempfile::tempdir().unwrap();
    let mut store = BackupStore::open(tmp.path()).unwrap();
    let pipeline = AdmissionPipeline::new(
        gate_alice(),
        Arc::new(AllowReauth),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    let admission = BackupAdmission::new(pipeline);

    let owner = key(55);
    let blob = create_backup(&owner.to_bytes(), PASSPHRASE).unwrap();
    let kh = key_hash(&owner.verifying_key().to_bytes());
    let upload_sig = sign_upload(&owner, &blob);
    let up_env = carrier(BACKUP_UPLOAD_DOMAIN, "alice", &key(51), TENANT_A, blob.clone());
    let _ = admission.admit_upload(op("bk-del-idem-up"), &up_env, &ctx("alice", TENANT_A), &mut store, &kh, &blob, &upload_sig).unwrap();

    let del_msg = delete_message(&kh);
    let del_sig = sign_delete(&owner, &kh);
    let del_env = carrier(BACKUP_DELETE_DOMAIN, "alice", &key(51), TENANT_A, del_msg);

    let first = admission.admit_delete(op("bk-del-idem"), &del_env, &ctx("alice", TENANT_A), &mut store, &kh, &del_sig).unwrap();
    assert!(matches!(first, BackupAdmissionOutcome::Committed { .. }));
    assert!(store.get(&kh).unwrap().is_none());

    for _ in 0..5 {
        let replay = admission.admit_delete(op("bk-del-idem"), &del_env, &ctx("alice", TENANT_A), &mut store, &kh, &del_sig).unwrap();
        assert!(matches!(replay, BackupAdmissionOutcome::Replayed { .. }));
    }
}

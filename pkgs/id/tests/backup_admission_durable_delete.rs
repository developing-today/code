//! Durable upload + delete restart idempotency oracle for
//! `BackupAdmission::durable` (P-ING-06, issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use ed25519_dalek::SigningKey;
use id::admission::{OperationId, Reauthorizer};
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

#[test]
fn durable_upload_and_delete_both_resolve_already_committed_after_restart() {
    let dir = tempfile::tempdir().unwrap();
    let alice = key(11);
    let alice_pub = alice.verifying_key().to_bytes();
    let blob = create_backup(PASSPHRASE, &[11; 32]).unwrap().envelope;
    let up_sig = sign_upload(&alice, &blob, 1).unwrap();
    let up_env = carrier(BACKUP_UPLOAD_DOMAIN, &alice, blob);
    let del_sig = sign_delete(&alice, 1);
    let del_env = carrier(
        BACKUP_DELETE_DOMAIN,
        &alice,
        delete_message(&key_hash(&alice_pub), 1),
    );
    let op_up = OperationId::new("op-dur-up").unwrap();
    let op_del = OperationId::new("op-dur-del").unwrap();

    let mut store = BackupStore::new();
    {
        let adm = BackupAdmission::durable(dir.path(), gate(), Arc::new(AlwaysOk));
        adm.admit_upload(
            &mut store,
            op_up.clone(),
            &up_env,
            &alice_pub,
            1,
            &up_sig,
            &ctx(),
            100,
        )
        .unwrap();
        adm.admit_delete(
            &mut store,
            op_del.clone(),
            &del_env,
            &alice_pub,
            1,
            &del_sig,
            &ctx(),
        )
        .unwrap();
    }

    let adm2 = BackupAdmission::durable(dir.path(), gate(), Arc::new(AlwaysOk));
    assert!(matches!(
        adm2.admit_upload(
            &mut store,
            op_up,
            &up_env,
            &alice_pub,
            1,
            &up_sig,
            &ctx(),
            200
        )
        .unwrap(),
        BackupAdmissionOutcome::AlreadyCommitted { .. }
    ));
    assert!(matches!(
        adm2.admit_delete(
            &mut store,
            op_del,
            &del_env,
            &alice_pub,
            1,
            &del_sig,
            &ctx()
        )
        .unwrap(),
        BackupAdmissionOutcome::AlreadyCommitted { .. }
    ));
    assert!(store.tombstone(&alice_pub).is_some());
}

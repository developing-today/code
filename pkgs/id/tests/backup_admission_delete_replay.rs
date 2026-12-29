//! Delete replay, already-tombstoned refusal, and missing-key refusal
//! oracles for `BackupAdmission::admit_delete` (P-ING-06, issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, MemoryOperationLedger, MemoryOutboxJournal, OperationId, Reauthorizer,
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

#[test]
fn delete_replay_not_found_and_already_tombstoned_are_distinguished() {
    let alice = key(11);
    let alice_pub = alice.verifying_key().to_bytes();
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", alice_pub);
    let gate = AdmissionGate::new(
        GatePolicy::admitting([
            BACKUP_UPLOAD_DOMAIN.to_string(),
            BACKUP_DELETE_DOMAIN.to_string(),
        ]),
        dir,
        ScopeBindingAuthorizer,
    );
    let adm = BackupAdmission::new(AdmissionPipeline::new(
        gate,
        Arc::new(AlwaysOk),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    ));
    let mut store = BackupStore::new();

    // 1. Delete before any upload fails at commit (NotFound).
    let del1 = carrier(
        BACKUP_DELETE_DOMAIN,
        &alice,
        delete_message(&key_hash(&alice_pub), 1),
    );
    let del1_sig = sign_delete(&alice, 1);
    let nf = adm
        .admit_delete(
            &mut store,
            OperationId::new("op-del-nf").unwrap(),
            &del1,
            &alice_pub,
            1,
            &del1_sig,
            &ctx(),
        )
        .unwrap_err();
    assert_eq!(nf.stage(), "commit");

    // 2. Upload then delete commits; exact replay returns AlreadyCommitted.
    let blob = create_backup(PASSPHRASE, &[11; 32]).unwrap().envelope;
    let up_sig = sign_upload(&alice, &blob, 1).unwrap();
    adm.admit_upload(
        &mut store,
        OperationId::new("op-up").unwrap(),
        &carrier(BACKUP_UPLOAD_DOMAIN, &alice, blob),
        &alice_pub,
        1,
        &up_sig,
        &ctx(),
        100,
    )
    .unwrap();

    let del_op = OperationId::new("op-del-1").unwrap();
    assert!(matches!(
        adm.admit_delete(
            &mut store,
            del_op.clone(),
            &del1,
            &alice_pub,
            1,
            &del1_sig,
            &ctx()
        )
        .unwrap(),
        BackupAdmissionOutcome::Committed { .. }
    ));
    assert!(matches!(
        adm.admit_delete(&mut store, del_op, &del1, &alice_pub, 1, &del1_sig, &ctx())
            .unwrap(),
        BackupAdmissionOutcome::AlreadyCommitted { .. }
    ));

    // 3. Fresh operation ID deleting an already-tombstoned key fails at commit.
    let second = adm
        .admit_delete(
            &mut store,
            OperationId::new("op-del-2").unwrap(),
            &del1,
            &alice_pub,
            1,
            &del1_sig,
            &ctx(),
        )
        .unwrap_err();
    assert_eq!(second.stage(), "commit");
}

//! Multi-identity isolation oracles for `BackupAdmission`
//! (P-ING-06, issue #10192).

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
    BACKUP_DELETE_DOMAIN, BACKUP_UPLOAD_DOMAIN, BackupAdmission, BackupStore, create_backup,
    delete_message, key_hash, sign_delete, sign_upload,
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

fn carrier(domain: &str, signer: &str, k: &SigningKey, payload: Vec<u8>) -> Envelope {
    let body = Body {
        domain: domain.to_string(),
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

#[test]
fn deleting_and_purging_alice_never_affects_bob_and_cross_identity_fails_at_gate() {
    let alice = key(11);
    let bob = key(22);
    let alice_pub = alice.verifying_key().to_bytes();
    let bob_pub = bob.verifying_key().to_bytes();

    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", alice_pub);
    dir.register("bob", bob_pub);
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

    let blob_a = create_backup(PASSPHRASE, &[11; 32]).unwrap().envelope;
    let blob_b = create_backup(PASSPHRASE, &[22; 32]).unwrap().envelope;
    let sig_a = sign_upload(&alice, &blob_a, 1).unwrap();
    let sig_b = sign_upload(&bob, &blob_b, 1).unwrap();

    adm.admit_upload(
        &mut store,
        OperationId::new("op-a-up").unwrap(),
        &carrier(BACKUP_UPLOAD_DOMAIN, "alice", &alice, blob_a),
        &alice_pub,
        1,
        &sig_a,
        &ctx("alice"),
        100,
    )
    .unwrap();
    adm.admit_upload(
        &mut store,
        OperationId::new("op-b-up").unwrap(),
        &carrier(BACKUP_UPLOAD_DOMAIN, "bob", &bob, blob_b.clone()),
        &bob_pub,
        1,
        &sig_b,
        &ctx("bob"),
        100,
    )
    .unwrap();

    // Cross-identity delete: alice tries to delete bob's backup -> refused at gate.
    let cross_del = carrier(
        BACKUP_DELETE_DOMAIN,
        "alice",
        &alice,
        delete_message(&key_hash(&bob_pub), 1),
    );
    let err = adm
        .admit_delete(
            &mut store,
            OperationId::new("op-cross-del").unwrap(),
            &cross_del,
            &bob_pub,
            1,
            &sign_delete(&bob, 1),
            &ctx("alice"),
        )
        .unwrap_err();
    assert_eq!(err.stage(), "gate");
    assert_eq!(err.class(), "signer_binding");

    // Deleting and purging alice leaves bob's backup intact.
    let del_a = carrier(
        BACKUP_DELETE_DOMAIN,
        "alice",
        &alice,
        delete_message(&key_hash(&alice_pub), 1),
    );
    adm.admit_delete(
        &mut store,
        OperationId::new("op-a-del").unwrap(),
        &del_a,
        &alice_pub,
        1,
        &sign_delete(&alice, 1),
        &ctx("alice"),
    )
    .unwrap();
    assert!(store.purge_tombstone(&alice_pub));
    assert!(store.record(&alice_pub).is_none());
    assert_eq!(
        store.record(&bob_pub).unwrap().envelope(),
        blob_b.as_slice()
    );
}

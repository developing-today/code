//! Upload epoch monotonicity oracle for `BackupAdmission`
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
    BACKUP_UPLOAD_DOMAIN, BackupAdmission, BackupAdmissionOutcome, BackupStore, create_backup,
    sign_upload,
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

fn carrier(k: &SigningKey, payload: Vec<u8>) -> Envelope {
    let body = Body {
        domain: BACKUP_UPLOAD_DOMAIN.to_string(),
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
fn strictly_increasing_epochs_commit_and_non_increasing_epochs_fail_commit() {
    let alice = key(11);
    let alice_pub = alice.verifying_key().to_bytes();
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", alice_pub);
    let gate = AdmissionGate::new(
        GatePolicy::admitting([BACKUP_UPLOAD_DOMAIN.to_string()]),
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
    let blob = create_backup(PASSPHRASE, &[11; 32]).unwrap().envelope;
    let ctx = AdmissionContext::new("alice", TENANT_A, "admission:write").unwrap();

    for (idx, epoch) in [1u64, 5, 10].into_iter().enumerate() {
        let sig = sign_upload(&alice, &blob, epoch).unwrap();
        let env = carrier(&alice, blob.clone());
        assert!(matches!(
            adm.admit_upload(
                &mut store,
                OperationId::new(format!("op-ok-{idx}")).unwrap(),
                &env,
                &alice_pub,
                epoch,
                &sig,
                &ctx,
                100 + epoch,
            )
            .unwrap(),
            BackupAdmissionOutcome::Committed { .. }
        ));
        assert_eq!(store.record(&alice_pub).unwrap().epoch(), epoch);
    }

    for (idx, stale) in [10u64, 9, 0].into_iter().enumerate() {
        let sig = sign_upload(&alice, &blob, stale).unwrap();
        let env = carrier(&alice, blob.clone());
        let err = adm
            .admit_upload(
                &mut store,
                OperationId::new(format!("op-stale-{idx}")).unwrap(),
                &env,
                &alice_pub,
                stale,
                &sig,
                &ctx,
                500,
            )
            .unwrap_err();
        assert_eq!(err.stage(), "commit");
        assert_eq!(store.record(&alice_pub).unwrap().epoch(), 10);
    }
}

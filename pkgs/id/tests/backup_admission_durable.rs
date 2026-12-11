//! Durable restart and policy-epoch oracles for `BackupAdmission::durable`
//! (P-ING-06, issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use ed25519_dalek::SigningKey;
use id::admission::{
    DurableEpochReauthorizer, FilePolicyEpochSource, OperationId, PolicyEpochSource, Reauthorizer,
};
use id::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id::backup::{
    BACKUP_DELETE_DOMAIN, BACKUP_UPLOAD_DOMAIN, BackupAdmission, BackupAdmissionOutcome,
    BackupStore, create_backup, sign_upload,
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

fn ctx() -> AdmissionContext {
    AdmissionContext::new("alice", TENANT_A, "admission:write").unwrap()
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
fn committed_upload_survives_restart_as_already_committed() {
    let dir = tempfile::tempdir().unwrap();
    let alice = key(11);
    let alice_pub = alice.verifying_key().to_bytes();
    let blob = create_backup(PASSPHRASE, &[11; 32]).unwrap().envelope;
    let sig = sign_upload(&alice, &blob, 1).unwrap();
    let env = carrier(&alice, blob);
    let op = OperationId::new("op-backup-durable-1").unwrap();

    let mut store = BackupStore::new();
    let first_receipt = {
        let adm = BackupAdmission::durable(dir.path(), gate(), Arc::new(AlwaysOk));
        match adm
            .admit_upload(
                &mut store,
                op.clone(),
                &env,
                &alice_pub,
                1,
                &sig,
                &ctx(),
                1000,
            )
            .unwrap()
        {
            BackupAdmissionOutcome::Committed { receipt, .. } => receipt,
            other => panic!("expected Committed, got {other:?}"),
        }
    };

    // Simulated restart: fresh BackupAdmission::durable over the same dir.
    let adm2 = BackupAdmission::durable(dir.path(), gate(), Arc::new(AlwaysOk));
    match adm2
        .admit_upload(&mut store, op, &env, &alice_pub, 1, &sig, &ctx(), 2000)
        .unwrap()
    {
        BackupAdmissionOutcome::AlreadyCommitted { receipt } => {
            assert_eq!(receipt.envelope_id(), first_receipt.envelope_id());
        }
        other => panic!("expected AlreadyCommitted after restart, got {other:?}"),
    }
}

#[test]
fn durable_policy_epoch_persists_across_restart() {
    let dir = tempfile::tempdir().unwrap();
    let epoch_path = dir.path().join("policy-epoch");
    let source = FilePolicyEpochSource::new(&epoch_path);
    source.advance_to(7).unwrap();

    let alice = key(11);
    let alice_pub = alice.verifying_key().to_bytes();
    let blob = create_backup(PASSPHRASE, &[11; 32]).unwrap().envelope;
    let sig = sign_upload(&alice, &blob, 1).unwrap();
    let env = carrier(&alice, blob);

    let mut store = BackupStore::new();
    let reauth = DurableEpochReauthorizer::new(FilePolicyEpochSource::new(&epoch_path), AlwaysOk);
    let adm = BackupAdmission::durable(dir.path(), gate(), Arc::new(reauth));
    match adm
        .admit_upload(
            &mut store,
            OperationId::new("op-backup-epoch-7").unwrap(),
            &env,
            &alice_pub,
            1,
            &sig,
            &ctx(),
            1000,
        )
        .unwrap()
    {
        BackupAdmissionOutcome::Committed { policy_epoch, .. } => assert_eq!(policy_epoch, 7),
        other => panic!("expected Committed with epoch 7, got {other:?}"),
    }
}

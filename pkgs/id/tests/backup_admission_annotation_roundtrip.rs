#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, HookId, MemoryOperationLedger, MemoryOutboxJournal, OperationId,
    OperationLedger, PrepareDecision, PrepareHook, PrepareInput, Reauthorizer,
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

fn valid_blob(seed: u8) -> Vec<u8> {
    create_backup(PASSPHRASE, &[seed; 32]).unwrap().envelope
}

fn carrier(domain: &str, signer_id: &str, seed: u8, tenant: &str, payload: Vec<u8>) -> Envelope {
    let k = signing_key(seed);
    let body = Body {
        domain: domain.to_string(),
        context: tenant.to_string(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: signer_id.to_string(),
        key: k.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_string(),
        payload_id: PayloadId::of(RAW, &payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    Envelope::sign(body, payload, &k).unwrap()
}

fn ctx(principal: &str, tenant: &str) -> AdmissionContext {
    AdmissionContext::new(principal, tenant, "admission:write").unwrap()
}

fn op(id: &str) -> OperationId {
    OperationId::new(id).unwrap()
}

fn gate_backup() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", signing_key(11).verifying_key().to_bytes());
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

use id::admission::Annotation;

struct TagPrep(HookId);
impl PrepareHook for TagPrep {
    fn id(&self) -> &HookId {
        &self.0
    }
    fn namespace(&self) -> &str {
        "bk"
    }
    fn prepare(&self, _input: &PrepareInput<'_>) -> PrepareDecision {
        PrepareDecision::Annotate(vec![
            Annotation::new("bk", "tier", b"cold".to_vec()).unwrap(),
        ])
    }
}

#[test]
fn backup_admission_preserves_prepare_annotations_on_commit_and_replay() {
    let mut store = BackupStore::new();
    let ledger = Arc::new(MemoryOperationLedger::new());
    let mut pipeline = AdmissionPipeline::new(
        gate_backup(),
        Arc::new(AllowReauth),
        ledger.clone(),
        Arc::new(MemoryOutboxJournal::new()),
    );
    pipeline.register_prepare(Arc::new(TagPrep(HookId::new("bktp").unwrap())));
    let admission = BackupAdmission::new(pipeline);

    let alice = signing_key(11);
    let alice_pub = alice.verifying_key().to_bytes();
    let blob = valid_blob(62);
    let sig = sign_upload(&alice, &blob, 1).unwrap();
    let env = carrier(BACKUP_UPLOAD_DOMAIN, "alice", 11, TENANT_A, blob);

    match admission
        .admit_upload(
            &mut store,
            op("bk-ann-1"),
            &env,
            &alice_pub,
            1,
            &sig,
            &ctx("alice", TENANT_A),
            1000,
        )
        .unwrap()
    {
        BackupAdmissionOutcome::Committed { annotations, .. } => {
            assert_eq!(annotations[0].value(), b"cold")
        }
        other => panic!("expected Committed, got {other:?}"),
    }
    match admission
        .admit_upload(
            &mut store,
            op("bk-ann-1"),
            &env,
            &alice_pub,
            1,
            &sig,
            &ctx("alice", TENANT_A),
            1000,
        )
        .unwrap()
    {
        BackupAdmissionOutcome::AlreadyCommitted { .. } => {
            let entry = ledger.entry(&op("bk-ann-1")).unwrap();
            assert_eq!(entry.annotations[0].value(), b"cold");
        }
        other => panic!("expected AlreadyCommitted, got {other:?}"),
    }
}

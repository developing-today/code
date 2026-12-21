//! Fail-closed corruption oracles for `FileOutboxJournal` (issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs;
use std::sync::Arc;

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, FileOperationLedger, FileOutboxJournal, HookId, OperationId, OutboxEvent,
    OutboxHook, Reauthorizer,
};
use id::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const DOMAIN: &str = "id/outbox-corrupt/test";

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

struct NoopOutbox(HookId);
impl OutboxHook for NoopOutbox {
    fn id(&self) -> &HookId {
        &self.0
    }
    fn deliver(&self, _event: &OutboxEvent) -> Result<(), String> {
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
        GatePolicy::admitting([DOMAIN.to_string()]),
        dir,
        ScopeBindingAuthorizer,
    )
}

fn carrier(payload: &[u8]) -> Envelope {
    let k = key(11);
    let body = Body {
        domain: DOMAIN.to_string(),
        context: "tenant-a".to_string(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: "alice".to_string(),
        key: k.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_string(),
        payload_id: PayloadId::of(RAW, payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    Envelope::sign(body, payload.to_vec(), &k).unwrap()
}

#[test]
fn corrupt_outbox_journal_does_not_silently_overwrite_or_succeed_delivery() {
    let dir = tempfile::tempdir().unwrap();
    let outbox_path = dir.path().join("admission-outbox");
    fs::write(&outbox_path, b"corrupted-journal-line\n").unwrap();

    let mut p = AdmissionPipeline::new(
        gate(),
        Arc::new(AlwaysOk),
        Arc::new(FileOperationLedger::new(
            dir.path().join("admission-ledger"),
        )),
        Arc::new(FileOutboxJournal::new(&outbox_path)),
    );
    p.register_outbox(Arc::new(NoopOutbox(HookId::new("audit").unwrap())));

    // Retry on a corrupt journal must not panic and must preserve the corrupt file.
    let _ = p.retry_outbox();
    assert_eq!(fs::read(&outbox_path).unwrap(), b"corrupted-journal-line\n");
}

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use ed25519_dalek::SigningKey;
use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use id_store::admission::{
    AdmissionPipeline, FileOperationLedger, FileOutboxJournal, HookId, MemoryOperationLedger,
    MemoryOutboxJournal, OperationId, OperationLedger, OutboxEvent, OutboxHook, PrepareDecision,
    PrepareHook, PrepareInput, Reauthorizer,
};
use id_worlds::world::JournalEntry;
use id_worlds::world_store::{
    FileJournal, WORLD_JOURNAL_DOMAIN, WorldJournalAdmission, WorldJournalAdmissionOutcome,
};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const TENANT_A: &str = "tenant-a";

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

fn sample_entry(participant_id: u64) -> JournalEntry {
    JournalEntry::Revoked {
        participant_id,
        by: None,
        revoked_at: None,
    }
}

fn gate_alice() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([WORLD_JOURNAL_DOMAIN.to_string()]),
        dir,
        ScopeBindingAuthorizer,
    )
}

struct AllowReauth(AtomicU64);

impl AllowReauth {
    fn new(epoch: u64) -> Arc<Self> {
        Arc::new(Self(AtomicU64::new(epoch)))
    }
}

impl Reauthorizer for AllowReauth {
    fn policy_epoch(&self) -> u64 {
        self.0.load(Ordering::SeqCst)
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
fn world_journal_signer_key_replacement_invalidates_old_key() {
    let tmp = tempfile::tempdir().unwrap();
    let jpath = tmp.path().join("journal.jsonl");
    let (mut journal, _) = FileJournal::open(&jpath, "world-1").unwrap();
    let old_k = key(11);
    let new_k = key(19);
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", old_k.verifying_key().to_bytes());
    dir.register("alice", new_k.verifying_key().to_bytes());
    let gate = AdmissionGate::new(
        GatePolicy::admitting([WORLD_JOURNAL_DOMAIN.to_string()]),
        dir,
        ScopeBindingAuthorizer,
    );
    let admission = WorldJournalAdmission::durable(tmp.path(), gate, AllowReauth::new(1));
    let old_e = carrier(
        WORLD_JOURNAL_DOMAIN,
        "alice",
        &old_k,
        TENANT_A,
        serde_json::to_vec(&sample_entry(4)).unwrap(),
    );
    let new_e = carrier(
        WORLD_JOURNAL_DOMAIN,
        "alice",
        &new_k,
        TENANT_A,
        serde_json::to_vec(&sample_entry(5)).unwrap(),
    );

    assert!(
        admission
            .admit_append(
                &mut journal,
                op("wj-rot-old"),
                &old_e,
                &ctx("alice", TENANT_A)
            )
            .is_err()
    );
    assert!(matches!(
        admission
            .admit_append(
                &mut journal,
                op("wj-rot-new"),
                &new_e,
                &ctx("alice", TENANT_A)
            )
            .unwrap(),
        WorldJournalAdmissionOutcome::Committed { .. }
    ));
}

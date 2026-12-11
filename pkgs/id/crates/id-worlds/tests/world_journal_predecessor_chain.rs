#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;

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
fn predecessor_linked_journal_envelopes_commit_with_distinct_receipts() {
    let dir = tempfile::tempdir().unwrap();
    let jpath = dir.path().join("journal.jsonl");
    let (mut journal, initial) = FileJournal::open(&jpath, "world-pred").unwrap();
    let initial_len = initial.len();

    let pipeline = AdmissionPipeline::new(
        gate_alice(),
        AllowReauth::new(1),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    let admission = WorldJournalAdmission::new(pipeline);
    let alice = key(11);

    let env1 = carrier(
        WORLD_JOURNAL_DOMAIN,
        "alice",
        &alice,
        TENANT_A,
        serde_json::to_vec(&sample_entry(1)).unwrap(),
    );
    let id1 = env1.id(RAW).unwrap();
    let p2 = serde_json::to_vec(&sample_entry(2)).unwrap();
    let env2 = Envelope::sign(
        Body {
            domain: WORLD_JOURNAL_DOMAIN.to_string(),
            context: TENANT_A.to_string(),
            subject: None,
            graph: None,
            predecessor: Some(id1.clone()),
            signer_id: "alice".to_string(),
            key: alice.verifying_key().to_bytes(),
            suite: SUITE_ED25519.to_string(),
            payload_id: PayloadId::of(RAW, &p2).unwrap(),
            payload_length: p2.len() as u64,
        },
        p2,
        &alice,
    )
    .unwrap();

    let o1 = admission
        .admit_append(&mut journal, op("op-p1"), &env1, &ctx("alice", TENANT_A))
        .unwrap();
    let o2 = admission
        .admit_append(&mut journal, op("op-p2"), &env2, &ctx("alice", TENANT_A))
        .unwrap();
    let r1 = match o1 {
        WorldJournalAdmissionOutcome::Committed { receipt, .. } => receipt.envelope_id().clone(),
        WorldJournalAdmissionOutcome::AlreadyCommitted { .. } => panic!("expected commit"),
    };
    let r2 = match o2 {
        WorldJournalAdmissionOutcome::Committed { receipt, .. } => receipt.envelope_id().clone(),
        WorldJournalAdmissionOutcome::AlreadyCommitted { .. } => panic!("expected commit"),
    };
    assert_ne!(r1, r2);

    drop(journal);
    let (_reopened, entries) = FileJournal::open(&jpath, "world-pred").unwrap();
    assert_eq!(entries.len(), initial_len + 2);
}

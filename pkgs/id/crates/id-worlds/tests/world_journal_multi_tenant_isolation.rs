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
fn world_journal_enforces_cross_tenant_isolation() {
    let tmp = tempfile::tempdir().unwrap();
    let jpath = tmp.path().join("journal.jsonl");
    let (mut journal, initial) = FileJournal::open(&jpath, "world-mt").unwrap();
    let admission = WorldJournalAdmission::durable(tmp.path(), gate_alice(), AllowReauth::new(1));

    let ea = carrier(
        WORLD_JOURNAL_DOMAIN,
        "alice",
        &key(11),
        TENANT_A,
        serde_json::to_vec(&sample_entry(1)).unwrap(),
    );
    let eb = carrier(
        WORLD_JOURNAL_DOMAIN,
        "alice",
        &key(11),
        "tenant-b",
        serde_json::to_vec(&sample_entry(2)).unwrap(),
    );

    assert!(
        admission
            .admit_append(
                &mut journal,
                op("wj-mt-bad1"),
                &ea,
                &ctx("alice", "tenant-b")
            )
            .is_err()
    );
    assert!(
        admission
            .admit_append(&mut journal, op("wj-mt-bad2"), &eb, &ctx("alice", TENANT_A))
            .is_err()
    );
    assert!(matches!(
        admission
            .admit_append(&mut journal, op("wj-mt-ok1"), &ea, &ctx("alice", TENANT_A))
            .unwrap(),
        WorldJournalAdmissionOutcome::Committed { .. }
    ));
    assert!(matches!(
        admission
            .admit_append(
                &mut journal,
                op("wj-mt-ok2"),
                &eb,
                &ctx("alice", "tenant-b")
            )
            .unwrap(),
        WorldJournalAdmissionOutcome::Committed { .. }
    ));

    drop(journal);
    let (_, entries) = FileJournal::open(&jpath, "world-mt").unwrap();
    assert_eq!(entries.len(), initial.len() + 2);
}

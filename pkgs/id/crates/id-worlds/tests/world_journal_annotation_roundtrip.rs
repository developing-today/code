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
    AdmissionPipeline, Annotation, FileOperationLedger, FileOutboxJournal, HookId,
    MemoryOperationLedger, MemoryOutboxJournal, OperationId, OperationLedger, OutboxEvent,
    OutboxHook, PrepareDecision, PrepareHook, PrepareInput, Reauthorizer,
};
use id_worlds::world::JournalEntry;
use id_worlds::world_store::{
    FileJournal, WORLD_JOURNAL_DOMAIN, WorldJournalAdmission, WorldJournalAdmissionOutcome,
};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const TENANT_A: &str = "tenant-a";
const TENANT_B: &str = "tenant-b";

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

fn sample_entry(seq: u64) -> JournalEntry {
    JournalEntry::Revoked {
        participant_id: seq,
        by: None,
        revoked_at: None,
    }
}

fn entry_payload(entry: &JournalEntry) -> Vec<u8> {
    serde_json::to_vec(entry).unwrap()
}

fn gate_alice() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(21).verifying_key().to_bytes());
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

struct TagPrepare(HookId);

impl PrepareHook for TagPrepare {
    fn id(&self) -> &HookId {
        &self.0
    }
    fn namespace(&self) -> &str {
        "world"
    }
    fn prepare(&self, _input: &PrepareInput<'_>) -> PrepareDecision {
        PrepareDecision::Annotate(vec![
            Annotation::new("world", "shard", b"west-1".to_vec()).unwrap(),
        ])
    }
}

#[test]
fn world_journal_preserves_prepare_annotations_on_commit_and_replay() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut journal, _initial) =
        FileJournal::open(&tmp.path().join("world.journal"), "world-ann").unwrap();
    let ledger = Arc::new(MemoryOperationLedger::new());
    let mut pipeline = AdmissionPipeline::new(
        gate_alice(),
        AllowReauth::new(1),
        ledger.clone(),
        Arc::new(MemoryOutboxJournal::new()),
    );
    pipeline.register_prepare(Arc::new(TagPrepare(HookId::new("shard-tag").unwrap())));
    let admission = WorldJournalAdmission::new(pipeline);
    let env = carrier(
        WORLD_JOURNAL_DOMAIN,
        "alice",
        &key(21),
        TENANT_A,
        entry_payload(&sample_entry(3)),
    );

    let c = admission
        .admit_append(&mut journal, op("wj-ann-1"), &env, &ctx("alice", TENANT_A))
        .unwrap();
    let r = admission
        .admit_append(&mut journal, op("wj-ann-1"), &env, &ctx("alice", TENANT_A))
        .unwrap();

    match c {
        WorldJournalAdmissionOutcome::Committed { annotations, .. } => {
            assert_eq!(annotations[0].value(), b"west-1")
        }
        other => panic!("expected Committed, got {other:?}"),
    }
    match r {
        WorldJournalAdmissionOutcome::AlreadyCommitted { .. } => {
            // The replay outcome carries no annotations; the preserved
            // annotations live on the ledger entry for the operation.
            let entry = ledger.entry(&op("wj-ann-1")).expect("ledger entry");
            assert_eq!(entry.annotations.len(), 1);
            assert_eq!(entry.annotations[0].value(), b"west-1");
        }
        other => panic!("expected AlreadyCommitted, got {other:?}"),
    }
}

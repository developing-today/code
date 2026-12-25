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

struct SelOutbox {
    id: HookId,
    fail: Arc<AtomicBool>,
    n: Arc<AtomicUsize>,
}

impl OutboxHook for SelOutbox {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn deliver(&self, _event: &OutboxEvent) -> Result<(), String> {
        if self.fail.load(Ordering::SeqCst) {
            Err("down".to_string())
        } else {
            self.n.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    }
}

#[test]
fn partial_outbox_failure_after_journal_append_retries_only_failed_hook() {
    let dir = tempfile::tempdir().unwrap();
    let jpath = dir.path().join("journal.jsonl");
    let (mut journal, _) = FileJournal::open(&jpath, "world-mob").unwrap();
    let n1 = Arc::new(AtomicUsize::new(0));
    let n2 = Arc::new(AtomicUsize::new(0));
    let n3 = Arc::new(AtomicUsize::new(0));
    let fail2 = Arc::new(AtomicBool::new(true));

    let mut pipeline = AdmissionPipeline::new(
        gate_alice(),
        AllowReauth::new(1),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    pipeline.register_outbox(Arc::new(SelOutbox {
        id: HookId::new("a").unwrap(),
        fail: Arc::new(AtomicBool::new(false)),
        n: n1.clone(),
    }));
    pipeline.register_outbox(Arc::new(SelOutbox {
        id: HookId::new("b").unwrap(),
        fail: fail2.clone(),
        n: n2.clone(),
    }));
    pipeline.register_outbox(Arc::new(SelOutbox {
        id: HookId::new("c").unwrap(),
        fail: Arc::new(AtomicBool::new(false)),
        n: n3.clone(),
    }));
    let admission = WorldJournalAdmission::new(pipeline);

    let env = carrier(
        WORLD_JOURNAL_DOMAIN,
        "alice",
        &key(11),
        TENANT_A,
        serde_json::to_vec(&sample_entry(8)).unwrap(),
    );
    let out = admission
        .admit_append(&mut journal, op("op-wmob"), &env, &ctx("alice", TENANT_A))
        .unwrap();
    match out {
        WorldJournalAdmissionOutcome::Committed { pending_outbox, .. } => {
            assert_eq!(pending_outbox, vec![HookId::new("b").unwrap()]);
        }
        WorldJournalAdmissionOutcome::AlreadyCommitted { .. } => panic!("unexpected replay"),
    }
    assert_eq!(
        (
            n1.load(Ordering::SeqCst),
            n2.load(Ordering::SeqCst),
            n3.load(Ordering::SeqCst)
        ),
        (1, 0, 1)
    );

    fail2.store(false, Ordering::SeqCst);
    assert!(admission.pipeline().retry_outbox().unwrap().is_empty());
    assert_eq!(
        (
            n1.load(Ordering::SeqCst),
            n2.load(Ordering::SeqCst),
            n3.load(Ordering::SeqCst)
        ),
        (1, 1, 1)
    );
}

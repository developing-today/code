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

struct CondOut(HookId, Arc<AtomicBool>, Arc<AtomicUsize>);
impl OutboxHook for CondOut {
    fn id(&self) -> &HookId {
        &self.0
    }
    fn deliver(&self, _event: &OutboxEvent) -> Result<(), String> {
        if self.1.load(Ordering::SeqCst) {
            Err("down".to_string())
        } else {
            self.2.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    }
}

#[test]
fn world_journal_file_outbox_selective_recovery_across_restart() {
    let tmp = tempfile::tempdir().unwrap();
    let jpath = tmp.path().join("journal.jsonl");
    let ldir = tmp.path().join("ledger");
    let odir = tmp.path().join("outbox");
    let ok_f = Arc::new(AtomicBool::new(false));
    let fail_f = Arc::new(AtomicBool::new(true));
    let c1 = Arc::new(AtomicUsize::new(0));
    let c2 = Arc::new(AtomicUsize::new(0));
    let env = carrier(
        WORLD_JOURNAL_DOMAIN,
        "alice",
        &key(11),
        TENANT_A,
        serde_json::to_vec(&sample_entry(5)).unwrap(),
    );

    {
        let (mut journal, _) = FileJournal::open(&jpath, "world-fosr").unwrap();
        let mut p = AdmissionPipeline::new(
            gate_alice(),
            AllowReauth::new(1),
            Arc::new(FileOperationLedger::new(&ldir)),
            Arc::new(FileOutboxJournal::new(&odir)),
        );
        p.register_outbox(Arc::new(CondOut(
            HookId::new("o1").unwrap(),
            ok_f.clone(),
            c1.clone(),
        )));
        p.register_outbox(Arc::new(CondOut(
            HookId::new("o2").unwrap(),
            fail_f.clone(),
            c2.clone(),
        )));
        let adm = WorldJournalAdmission::new(p);
        let _ = adm
            .admit_append(&mut journal, op("wj-fosr-1"), &env, &ctx("alice", TENANT_A))
            .unwrap();
        assert_eq!(
            (c1.load(Ordering::SeqCst), c2.load(Ordering::SeqCst)),
            (1, 0)
        );
    }

    fail_f.store(false, Ordering::SeqCst);
    let mut p2 = AdmissionPipeline::new(
        gate_alice(),
        AllowReauth::new(1),
        Arc::new(FileOperationLedger::new(&ldir)),
        Arc::new(FileOutboxJournal::new(&odir)),
    );
    p2.register_outbox(Arc::new(CondOut(
        HookId::new("o1").unwrap(),
        ok_f,
        c1.clone(),
    )));
    p2.register_outbox(Arc::new(CondOut(
        HookId::new("o2").unwrap(),
        fail_f,
        c2.clone(),
    )));
    let remaining = p2.retry_outbox().unwrap();
    assert!(remaining.is_empty());
    assert_eq!(
        (c1.load(Ordering::SeqCst), c2.load(Ordering::SeqCst)),
        (1, 1)
    );
}

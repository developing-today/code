#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

// ABI scope: host-side Rust integration test verifying `WorldJournalAdmission`
// prepare-hook short-circuiting over `FileJournal` in `id-worlds`. Exercises
// host Rust types only and invokes no guest FFI exports from
// `../../../examples/roc-world/ABI.md`, `../../../examples/roc-web-wasm/ABI.md`,
// or `../../../examples/roc-stdio/platform.roc`.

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

struct StepPrep {
    id: HookId,
    veto: bool,
    runs: Arc<AtomicUsize>,
}

impl PrepareHook for StepPrep {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn namespace(&self) -> &str {
        "step"
    }
    fn prepare(&self, _input: &PrepareInput<'_>) -> PrepareDecision {
        self.runs.fetch_add(1, Ordering::SeqCst);
        if self.veto {
            PrepareDecision::Veto {
                reason: "veto-2".to_string(),
            }
        } else {
            PrepareDecision::Proceed
        }
    }
}

#[test]
fn world_journal_prepare_veto_short_circuits_later_hooks_and_append() {
    let tmp = tempfile::tempdir().unwrap();
    let jpath = tmp.path().join("journal.jsonl");
    let (mut journal, initial) = FileJournal::open(&jpath, "world-1").unwrap();

    let r1 = Arc::new(AtomicUsize::new(0));
    let r2 = Arc::new(AtomicUsize::new(0));
    let r3 = Arc::new(AtomicUsize::new(0));
    let mut pipeline = AdmissionPipeline::new(
        gate_alice(),
        AllowReauth::new(1),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    pipeline.register_prepare(Arc::new(StepPrep {
        id: HookId::new("wj-p1").unwrap(),
        veto: false,
        runs: r1.clone(),
    }));
    pipeline.register_prepare(Arc::new(StepPrep {
        id: HookId::new("wj-p2").unwrap(),
        veto: true,
        runs: r2.clone(),
    }));
    pipeline.register_prepare(Arc::new(StepPrep {
        id: HookId::new("wj-p3").unwrap(),
        veto: false,
        runs: r3.clone(),
    }));

    let admission = WorldJournalAdmission::new(pipeline);
    let env = carrier(
        WORLD_JOURNAL_DOMAIN,
        "alice",
        &key(11),
        TENANT_A,
        serde_json::to_vec(&sample_entry(3)).unwrap(),
    );
    assert!(
        admission
            .admit_append(&mut journal, op("wj-sc-1"), &env, &ctx("alice", TENANT_A))
            .is_err()
    );

    assert_eq!(r1.load(Ordering::SeqCst), 1);
    assert_eq!(r2.load(Ordering::SeqCst), 1);
    assert_eq!(r3.load(Ordering::SeqCst), 0);
    drop(journal);
    let (_, entries) = FileJournal::open(&jpath, "world-1").unwrap();
    assert_eq!(entries.len(), initial.len());
}

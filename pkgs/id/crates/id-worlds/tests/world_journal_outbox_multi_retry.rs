//! Multi-attempt OutboxHook retry convergence oracle for `WorldJournalAdmission` (P-WR-03, issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use ed25519_dalek::SigningKey;
use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use id_store::admission::{
    AdmissionPipeline, Annotation, HookId, MemoryOperationLedger, MemoryOutboxJournal,
    OperationId, OutboxEvent, OutboxHook, PrepareDecision, PrepareHook, PrepareInput,
    Reauthorizer,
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

fn entry_payload(participant_id: u64) -> Vec<u8> {
    serde_json::to_vec(&JournalEntry::Revoked {
        participant_id,
        by: None,
        revoked_at: None,
    })
    .unwrap()
}

fn carrier(signer: &str, k: &SigningKey, payload: Vec<u8>) -> Envelope {
    let body = Body {
        domain: WORLD_JOURNAL_DOMAIN.to_owned(),
        context: TENANT_A.to_owned(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: signer.to_owned(),
        key: k.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_owned(),
        payload_id: PayloadId::of(RAW, &payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    Envelope::sign(body, payload, k).unwrap()
}

fn ctx(principal: &str) -> AdmissionContext {
    AdmissionContext::new(principal, TENANT_A, "admission:write").unwrap()
}

fn op(id: &str) -> OperationId {
    OperationId::new(id).unwrap()
}

fn gate_alice() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([WORLD_JOURNAL_DOMAIN.to_owned()]),
        dir,
        ScopeBindingAuthorizer,
    )
}

struct AlwaysAllow;
impl Reauthorizer for AlwaysAllow {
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

struct FailTwiceOutbox {
    id: HookId,
    calls: Arc<AtomicUsize>,
}

impl OutboxHook for FailTwiceOutbox {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn deliver(&self, _event: &OutboxEvent) -> Result<(), String> {
        let n = self.calls.fetch_add(1, Ordering::SeqCst);
        if n < 2 {
            Err(format!("attempt {n} failed"))
        } else {
            Ok(())
        }
    }
}

#[test]
fn outbox_hook_converges_after_multiple_retry_attempts() {
    let calls = Arc::new(AtomicUsize::new(0));
    let mut pipeline = AdmissionPipeline::new(
        gate_alice(),
        Arc::new(AlwaysAllow),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    pipeline.register_outbox(Arc::new(FailTwiceOutbox {
        id: HookId::new("retry-hook").unwrap(),
        calls: calls.clone(),
    }));
    let admission = WorldJournalAdmission::new(pipeline);
    let alice = key(11);
    let env = carrier("alice", &alice, entry_payload(1));
    let dir = tempfile::tempdir().unwrap();
    let jpath = dir.path().join("journal.jsonl");
    let (mut journal, _initial) = FileJournal::open(&jpath, "world-1").unwrap();
    let outcome = admission.admit_append(&mut journal, op("op-mretry"), &env, &ctx("alice")).unwrap();
    let WorldJournalAdmissionOutcome::Committed { pending_outbox, .. } = outcome else {
        panic!("expected Committed outcome");
    };
    assert_eq!(pending_outbox, vec![HookId::new("retry-hook").unwrap()]);
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    let still_pending = admission.pipeline().retry_pending_outbox(&op("op-mretry"));
    assert_eq!(still_pending, vec![HookId::new("retry-hook").unwrap()]);
    assert_eq!(calls.load(Ordering::SeqCst), 2);

    let done = admission.pipeline().retry_pending_outbox(&op("op-mretry"));
    assert!(done.is_empty());
    assert_eq!(calls.load(Ordering::SeqCst), 3);
}

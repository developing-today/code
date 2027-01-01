//! OutboxHook priority ordering oracle for `WorldJournalAdmission` (P-WR-03, issue #10192).
//!
//! ABI.md drift audit (Run 20270101-101352, base 7955e3f3a606):
//! Pure Rust `id-worlds` integration test for `WorldJournalAdmission`
//! outbox priority ordering; no `extern "C"`, `#[no_mangle]`, or Roc
//! host/WASM linear-memory FFI surface is exercised or exposed here.
//! Verified against `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`,
//! `pkgs/id/examples/roc-web-wasm/platform.roc`, and
//! `pkgs/id/examples/roc-stdio/platform.roc` (0 ABI drift; Refs #20792, #20785).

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
    AdmissionPipeline, Annotation, HookId, MemoryOperationLedger, MemoryOutboxJournal, OperationId,
    OutboxEvent, OutboxHook, PrepareDecision, PrepareHook, PrepareInput, Reauthorizer,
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

struct PrioOutbox {
    id: HookId,
    prio: i32,
    order: Arc<Mutex<Vec<String>>>,
}

impl OutboxHook for PrioOutbox {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn priority(&self) -> i32 {
        self.prio
    }
    fn deliver(&self, _event: &OutboxEvent) -> Result<(), String> {
        self.order.lock().unwrap().push(self.id.as_str().to_owned());
        Ok(())
    }
}

#[test]
fn outbox_hooks_deliver_in_ascending_priority_order() {
    let order = Arc::new(Mutex::new(Vec::new()));
    let mut pipeline = AdmissionPipeline::new(
        gate_alice(),
        Arc::new(AlwaysAllow),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    pipeline.register_outbox(Arc::new(PrioOutbox {
        id: HookId::new("z-last").unwrap(),
        prio: 20,
        order: order.clone(),
    }));
    pipeline.register_outbox(Arc::new(PrioOutbox {
        id: HookId::new("a-first").unwrap(),
        prio: -5,
        order: order.clone(),
    }));
    pipeline.register_outbox(Arc::new(PrioOutbox {
        id: HookId::new("m-mid").unwrap(),
        prio: 0,
        order: order.clone(),
    }));
    let admission = WorldJournalAdmission::new(pipeline);
    let alice = key(11);
    let env = carrier("alice", &alice, entry_payload(1));
    let dir = tempfile::tempdir().unwrap();
    let jpath = dir.path().join("journal.jsonl");
    let (mut journal, _initial) = FileJournal::open(&jpath, "world-1").unwrap();
    let outcome = admission
        .admit_append(&mut journal, op("op-prio-out"), &env, &ctx("alice"))
        .unwrap();
    let WorldJournalAdmissionOutcome::Committed { pending_outbox, .. } = outcome else {
        panic!("expected Committed outcome");
    };
    assert!(pending_outbox.is_empty());
    assert_eq!(*order.lock().unwrap(), vec!["a-first", "m-mid", "z-last"]);
}

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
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
    OperationLedger, OutboxEvent, OutboxHook, PrepareDecision, PrepareHook, PrepareInput,
    Reauthorizer,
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

fn sample_entry(participant_id: u64) -> JournalEntry {
    JournalEntry::Revoked {
        participant_id,
        by: None,
        revoked_at: None,
    }
}

fn gate_with_alice_bob() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    dir.register("bob", key(22).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([WORLD_JOURNAL_DOMAIN.to_string()]),
        dir,
        ScopeBindingAuthorizer,
    )
}

struct FlexReauth {
    epoch: AtomicU64,
    revoked: AtomicBool,
    calls: AtomicUsize,
}

impl FlexReauth {
    fn new(epoch: u64) -> Arc<Self> {
        Arc::new(Self {
            epoch: AtomicU64::new(epoch),
            revoked: AtomicBool::new(false),
            calls: AtomicUsize::new(0),
        })
    }
}

impl Reauthorizer for FlexReauth {
    fn policy_epoch(&self) -> u64 {
        self.epoch.load(Ordering::SeqCst)
    }
    fn reauthorize(
        &self,
        _receipt: &AdmissionReceipt,
        _context: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if self.revoked.load(Ordering::SeqCst) {
            Err(AdmissionRejection::Policy {
                problem: "revoked".to_string(),
            })
        } else {
            Ok(())
        }
    }
}

#[test]
fn durable_world_journal_admission_persists_across_restart() {
    let dir = tempfile::tempdir().unwrap();
    let jpath = dir.path().join("journal.jsonl");
    let alice = key(11);
    let e1 = serde_json::to_vec(&sample_entry(101)).unwrap();
    let e2 = serde_json::to_vec(&sample_entry(102)).unwrap();
    let env1 = carrier(WORLD_JOURNAL_DOMAIN, "alice", &alice, TENANT_A, e1);
    let env2 = carrier(WORLD_JOURNAL_DOMAIN, "alice", &alice, TENANT_A, e2);

    let (first_receipt, expected_len) = {
        let (mut journal, initial) = FileJournal::open(&jpath, "world-dur").unwrap();
        let admission =
            WorldJournalAdmission::durable(dir.path(), gate_with_alice_bob(), FlexReauth::new(3));
        let out = admission
            .admit_append(&mut journal, op("op-wj-1"), &env1, &ctx("alice", TENANT_A))
            .unwrap();
        match out {
            WorldJournalAdmissionOutcome::Committed { receipt, .. } => (receipt, initial.len() + 1),
            WorldJournalAdmissionOutcome::AlreadyCommitted { .. } => {
                panic!("expected fresh commit")
            }
        }
    };

    let (mut journal, entries_after_restart) = FileJournal::open(&jpath, "world-dur").unwrap();
    assert_eq!(entries_after_restart.len(), expected_len);
    let restarted =
        WorldJournalAdmission::durable(dir.path(), gate_with_alice_bob(), FlexReauth::new(4));

    let replay = restarted
        .admit_append(&mut journal, op("op-wj-1"), &env1, &ctx("alice", TENANT_A))
        .unwrap();
    match replay {
        WorldJournalAdmissionOutcome::AlreadyCommitted { receipt } => {
            assert_eq!(receipt.envelope_id(), first_receipt.envelope_id());
        }
        WorldJournalAdmissionOutcome::Committed { .. } => panic!("expected AlreadyCommitted"),
    }

    let rebind_err = restarted
        .admit_append(&mut journal, op("op-wj-1"), &env2, &ctx("alice", TENANT_A))
        .unwrap_err();
    assert_eq!(rebind_err.stage(), "replay");

    drop(journal);
    let (_reopened, final_entries) = FileJournal::open(&jpath, "world-dur").unwrap();
    assert_eq!(final_entries.len(), expected_len);
}

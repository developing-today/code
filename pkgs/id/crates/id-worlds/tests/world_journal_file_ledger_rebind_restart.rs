//! Integration test for durable `FileJournal` and `WorldJournalAdmission`
//! restart rebind refusal (`Refs #20792`, `Refs #20785`).
//!
//! ABI drift audit note: this suite exercises host-side admission and journal
//! persistence in `pkgs/id/crates/id-worlds/src/world_store.rs`
//! (`WORLD_JOURNAL_DOMAIN`, `FileJournal`, `WorldJournalAdmission`) alongside
//! `FileOperationLedger` and `FileOutboxJournal`. It operates strictly on the
//! Rust host layer above the Wasm32 guest ABI defined in
//! `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-world/platform.roc`, and
//! `pkgs/id/crates/id-worlds/src/sandbox.rs`, with no guest FFI or Roc
//! platform binding drift.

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

#[test]
fn world_journal_durable_ledger_refuses_rebind_after_restart() {
    let tmp = tempfile::tempdir().unwrap();
    let jpath = tmp.path().join("world.journal");
    let e1 = carrier(
        WORLD_JOURNAL_DOMAIN,
        "alice",
        &key(21),
        TENANT_A,
        entry_payload(&sample_entry(10)),
    );
    let e2 = carrier(
        WORLD_JOURNAL_DOMAIN,
        "alice",
        &key(21),
        TENANT_A,
        entry_payload(&sample_entry(11)),
    );

    {
        let (mut journal, _) = FileJournal::open(&jpath, "world-dur-rebind").unwrap();
        let admission =
            WorldJournalAdmission::durable(tmp.path(), gate_alice(), AllowReauth::new(1));
        let out = admission
            .admit_append(
                &mut journal,
                op("wj-dur-rebind-1"),
                &e1,
                &ctx("alice", TENANT_A),
            )
            .unwrap();
        assert!(matches!(
            out,
            WorldJournalAdmissionOutcome::Committed { .. }
        ));
    }

    let (mut journal, _) = FileJournal::open(&jpath, "world-dur-rebind").unwrap();
    let admission = WorldJournalAdmission::durable(tmp.path(), gate_alice(), AllowReauth::new(1));
    assert!(
        admission
            .admit_append(
                &mut journal,
                op("wj-dur-rebind-1"),
                &e2,
                &ctx("alice", TENANT_A)
            )
            .is_err()
    );
    drop(journal);
    let (_, entries) = FileJournal::open(&jpath, "world-dur-rebind").unwrap();
    // The Created header FileJournal::open writes for a new journal, plus
    // the one admitted entry; the refused rebind appended nothing.
    assert_eq!(entries.len(), 2);
}

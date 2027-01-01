#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! # ABI.md Drift Audit (`2027-01-01T02:08:43Z`)
//!
//! Audited against `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`, and
//! `pkgs/id/examples/roc-stdio/platform.roc` at base `9103e0d1851311df003b27945ef827588749e5ec`.
//!
//! - **Surface**: Pure Rust `id-worlds` integration test exercising truncated wire decoding and
//!   admission journal handling; defines no `extern "C"`, `#[no_mangle]`, `roc_fx_*`, or
//!   `roc_alloc` FFI symbols.
//! - **Drift Status**: Zero ABI drift detected; no Roc host/guest ABI surface is touched.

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
fn world_journal_refuses_truncated_wire_envelopes_before_append() {
    let tmp = tempfile::tempdir().unwrap();
    let jpath = tmp.path().join("world.journal");
    let (mut journal, initial) = FileJournal::open(&jpath, "world-trunc").unwrap();
    let initial_len = initial.len();
    let admission = WorldJournalAdmission::durable(tmp.path(), gate_alice(), AllowReauth::new(1));
    let original = carrier(
        WORLD_JOURNAL_DOMAIN,
        "alice",
        &key(21),
        TENANT_A,
        entry_payload(&sample_entry(7)),
    );
    let wire = original.canonical_bytes().unwrap();

    for cut in [0, 1, wire.len() / 3, wire.len() - 1] {
        let accepted = Envelope::decode(&wire[..cut])
            .ok()
            .and_then(|e| {
                admission
                    .admit_append(
                        &mut journal,
                        op(&format!("wj-trunc-{cut}")),
                        &e,
                        &ctx("alice", TENANT_A),
                    )
                    .ok()
            })
            .is_some();
        assert!(
            !accepted,
            "truncated wire length {cut} must not be admitted"
        );
    }
    drop(journal);
    let (_reopened, entries) = FileJournal::open(&jpath, "world-trunc").unwrap();
    assert_eq!(entries.len(), initial_len);
}

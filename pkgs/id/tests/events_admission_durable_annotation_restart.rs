//! Durable event-admission annotation restart integration tests.
//!
//! ABI drift audit boundary (Refs #20792, Refs #20785): pure-Rust integration
//! test suite with zero FFI exports, host shims, or Roc platform bindings;
//! audited against `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, and
//! `pkgs/id/examples/roc-stdio/platform.roc` with no ABI drift.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use std::sync::Arc;

use common::ingest::MemStorage;
use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, MemoryOperationLedger, MemoryOutboxJournal, OperationId, OperationLedger,
    Reauthorizer,
};
use id::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id::chain::{ChainExt, Event, sign};
use id::event_store::{EventStore, Ingest};
use id::events_admission::{
    BatchAdmissionItem, EVENTS_DOMAIN, EventsAdmission, EventsAdmissionOutcome,
};
use id::waiting::WaitingLimits;
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use p2panda_core::{Hash, SeqNum, SigningKey as ChainSigningKey};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const TENANT_A: &str = "tenant-a";

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn chain_key(seed: u8) -> ChainSigningKey {
    ChainSigningKey::from_bytes(&[seed; 32])
}

fn signed_event(seed: u8, seq: SeqNum, backlink: Option<Hash>) -> Event {
    let key = chain_key(seed);
    let ext = ChainExt {
        kind: "message".to_owned(),
        group: None,
        after: Vec::new(),
        tag: None,
        document: None,
        removes: None,
        note: None,
        link: None,
        checkpoint: None,
        rotation: None,
        chat: None,
        anchor: None,
        thread: None,
    };
    sign(&key, seq, backlink, None, ext).unwrap()
}

fn carrier_domain(
    domain: &str,
    signer_id: &str,
    seed: u8,
    tenant: &str,
    payload: Vec<u8>,
) -> Envelope {
    let k = signing_key(seed);
    let body = Body {
        domain: domain.to_string(),
        context: tenant.to_string(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: signer_id.to_string(),
        key: k.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_string(),
        payload_id: PayloadId::of(RAW, &payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    Envelope::sign(body, payload, &k).unwrap()
}

fn ctx(principal: &str, tenant: &str) -> AdmissionContext {
    AdmissionContext::new(principal, tenant, "admission:write").unwrap()
}

fn op(id: &str) -> OperationId {
    OperationId::new(id).unwrap()
}

fn gate_events() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", signing_key(11).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([EVENTS_DOMAIN.to_string()]),
        dir,
        ScopeBindingAuthorizer,
    )
}

struct AllowReauth;

impl Reauthorizer for AllowReauth {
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

use id::admission::{
    Annotation, FileOperationLedger, FileOutboxJournal, HookId, PrepareDecision, PrepareHook,
    PrepareInput,
};

struct TagPrep(HookId);
impl PrepareHook for TagPrep {
    fn id(&self) -> &HookId {
        &self.0
    }
    fn namespace(&self) -> &str {
        "evtag"
    }
    fn prepare(&self, _input: &PrepareInput<'_>) -> PrepareDecision {
        PrepareDecision::Annotate(vec![
            Annotation::new("evtag", "src", b"edge".to_vec()).unwrap(),
        ])
    }
}

#[test]
fn events_admission_durable_annotations_survive_restart() {
    let tmp = tempfile::tempdir().unwrap();
    let ldir = tmp.path().join("ledger");
    let odir = tmp.path().join("outbox");
    let ev = signed_event(11, 0, None);
    let env = carrier_domain(EVENTS_DOMAIN, "alice", 11, TENANT_A, ev.bytes.clone());

    {
        let storage = MemStorage::default();
        let mut store = EventStore::open_with(&storage, WaitingLimits::default(), 0).unwrap();
        let mut p = AdmissionPipeline::new(
            gate_events(),
            Arc::new(AllowReauth),
            Arc::new(FileOperationLedger::new(&ldir)),
            Arc::new(FileOutboxJournal::new(&odir)),
        );
        p.register_prepare(Arc::new(TagPrep(HookId::new("tp1").unwrap())));
        let adm = EventsAdmission::new(p);
        let _ = adm
            .admit(&mut store, op("ev-da-1"), &env, &ctx("alice", TENANT_A), 0)
            .unwrap();
    }

    let storage2 = MemStorage::default();
    let mut store2 = EventStore::open_with(&storage2, WaitingLimits::default(), 0).unwrap();
    let ledger2 = Arc::new(FileOperationLedger::new(&ldir));
    let p2 = AdmissionPipeline::new(
        gate_events(),
        Arc::new(AllowReauth),
        ledger2.clone(),
        Arc::new(FileOutboxJournal::new(&odir)),
    );
    let adm2 = EventsAdmission::new(p2);
    let replay = adm2
        .admit(&mut store2, op("ev-da-1"), &env, &ctx("alice", TENANT_A), 0)
        .unwrap();
    assert!(matches!(
        replay,
        EventsAdmissionOutcome::AlreadyCommitted { .. }
    ));
    // The annotations persist in the durable ledger's record of the op.
    let entry = ledger2
        .entry(&op("ev-da-1"))
        .expect("ledger entry after restart");
    assert!(
        entry
            .annotations
            .iter()
            .any(|a| a.namespace() == "evtag" && a.key() == "src")
    );
}

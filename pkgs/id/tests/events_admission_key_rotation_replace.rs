#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use std::sync::Arc;

use common::ingest::MemStorage;
use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, MemoryOperationLedger, MemoryOutboxJournal, OperationId, Reauthorizer,
};
use id::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id::chain::{ChainExt, Event, sign};
use id::event_store::EventStore;
use id::events_admission::{EVENTS_DOMAIN, EventsAdmission};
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

#[test]
fn events_admission_signer_key_replacement_invalidates_old_key() {
    let storage = MemStorage::default();
    let mut store = EventStore::open_with(&storage, WaitingLimits::default(), 0).unwrap();
    let mut dir = StaticSignerDirectory::new();
    dir.register(
        "alice",
        SigningKey::from_bytes(&[11u8; 32])
            .verifying_key()
            .to_bytes(),
    );
    dir.register(
        "alice",
        SigningKey::from_bytes(&[44u8; 32])
            .verifying_key()
            .to_bytes(),
    );
    let gate = AdmissionGate::new(
        GatePolicy::admitting([EVENTS_DOMAIN.to_string()]),
        dir,
        ScopeBindingAuthorizer,
    );
    let pipeline = AdmissionPipeline::new(
        gate,
        Arc::new(AllowReauth),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    let admission = EventsAdmission::new(pipeline);

    let ev1 = signed_event(11, 0, None);
    let ev2 = signed_event(44, 0, None);
    let e_old = carrier_domain(EVENTS_DOMAIN, "alice", 11, TENANT_A, ev1.bytes.clone());
    let e_new = carrier_domain(EVENTS_DOMAIN, "alice", 44, TENANT_A, ev2.bytes.clone());

    assert!(
        admission
            .admit(
                &mut store,
                op("ev-rot-old"),
                &e_old,
                &ctx("alice", TENANT_A),
                0
            )
            .is_err()
    );
    assert!(
        admission
            .admit(
                &mut store,
                op("ev-rot-new"),
                &e_new,
                &ctx("alice", TENANT_A),
                0
            )
            .is_ok()
    );
}

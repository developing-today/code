//! Multi-author shared-store batch admission and cross-author forgery
//! isolation oracles (P-WR-02, issue #10192).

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
use id::event_store::{EventStore, Ingest};
use id::events_admission::{
    BatchAdmissionItem, EVENTS_DOMAIN, EventsAdmission, EventsAdmissionOutcome,
};
use id::store_traits::SharedEventStore;
use id::waiting::WaitingLimits;
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use p2panda_core::{Hash, SeqNum, SigningKey as ChainSigningKey};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const TENANT_A: &str = "tenant-a";

struct AlwaysOk;
impl Reauthorizer for AlwaysOk {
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

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn signed_event(seed: u8, seq: SeqNum, backlink: Option<Hash>) -> Event {
    let ck = ChainSigningKey::from_bytes(&[seed; 32]);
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
    sign(&ck, seq, backlink, None, ext).unwrap()
}

fn carrier(signer: &str, seed: u8, event: &Event) -> Envelope {
    let k = key(seed);
    let body = Body {
        domain: EVENTS_DOMAIN.to_string(),
        context: TENANT_A.to_string(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: signer.to_string(),
        key: k.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_string(),
        payload_id: PayloadId::of(RAW, &event.bytes).unwrap(),
        payload_length: event.bytes.len() as u64,
    };
    Envelope::sign(body, event.bytes.clone(), &k).unwrap()
}

fn ctx(principal: &str) -> AdmissionContext {
    AdmissionContext::new(principal, TENANT_A, "admission:write").unwrap()
}

fn op(id: &str) -> OperationId {
    OperationId::new(id).unwrap()
}

#[test]
fn three_authors_commit_independently_and_cross_author_forgery_is_isolated() {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    dir.register("bob", key(22).verifying_key().to_bytes());
    dir.register("carol", key(33).verifying_key().to_bytes());
    let gate = AdmissionGate::new(
        GatePolicy::admitting([EVENTS_DOMAIN.to_string()]),
        dir,
        ScopeBindingAuthorizer,
    );
    let adm = EventsAdmission::new(AdmissionPipeline::new(
        gate,
        Arc::new(AlwaysOk),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    ));
    let storage = MemStorage::default();
    let shared = SharedEventStore::new(
        EventStore::open_with(&storage, WaitingLimits::default(), 0).unwrap(),
    );

    let a0 = signed_event(11, 0, None);
    let b0 = signed_event(22, 0, None);
    let c0 = signed_event(33, 0, None);

    let env_a = carrier("alice", 11, &a0);
    let env_b = carrier("bob", 22, &b0);
    let env_c = carrier("carol", 33, &c0);
    // Cross-author forgery: alice wraps bob's event.
    let env_cross = carrier("alice", 11, &b0);

    let ctx_a = ctx("alice");
    let ctx_b = ctx("bob");
    let ctx_c = ctx("carol");

    let items = [
        BatchAdmissionItem::new(op("op-a"), &env_a, &ctx_a),
        BatchAdmissionItem::new(op("op-cross"), &env_cross, &ctx_a),
        BatchAdmissionItem::new(op("op-b"), &env_b, &ctx_b),
        BatchAdmissionItem::new(op("op-c"), &env_c, &ctx_c),
    ];

    let out = adm.admit_batch_shared(&shared, &items, 0);
    assert!(matches!(
        &out[0],
        Ok(EventsAdmissionOutcome::Committed {
            ingest: Ingest::Accepted { .. },
            ..
        })
    ));
    assert_eq!(out[1].as_ref().unwrap_err().class(), "signer_binding");
    assert!(matches!(
        &out[2],
        Ok(EventsAdmissionOutcome::Committed {
            ingest: Ingest::Accepted { .. },
            ..
        })
    ));
    assert!(matches!(
        &out[3],
        Ok(EventsAdmissionOutcome::Committed {
            ingest: Ingest::Accepted { .. },
            ..
        })
    ));
    assert!(shared.read(|s| Ok(s.event_applied(&a0.id)?)).unwrap());
    assert!(shared.read(|s| Ok(s.event_applied(&b0.id)?)).unwrap());
    assert!(shared.read(|s| Ok(s.event_applied(&c0.id)?)).unwrap());
}

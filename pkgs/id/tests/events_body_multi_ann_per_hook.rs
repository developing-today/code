//! Multi-annotation PrepareHook ordering oracle for `EventsAdmission` (P-WR-02, issue #10192).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    dead_code,
    unused_imports
)]

mod common;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use common::ingest::MemStorage;
use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, Annotation, HookId, MemoryOperationLedger, MemoryOutboxJournal, OperationId,
    OutboxEvent, OutboxHook, PrepareDecision, PrepareHook, PrepareInput, Reauthorizer,
};
use id::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id::chain::{ChainExt, Event, sign};
use id::event_store::{EventStore, Ingest};
use id::events_admission::{EVENTS_DOMAIN, EventsAdmission, EventsAdmissionOutcome};
use id::waiting::WaitingLimits;
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use p2panda_core::{Hash, SeqNum, SigningKey as ChainSigningKey};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const TENANT_A: &str = "tenant-a";

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn signed_event(seed: u8, seq: SeqNum, backlink: Option<Hash>, body: Option<&[u8]>) -> Event {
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
    sign(&ck, seq, backlink, body, ext).unwrap()
}

fn carrier(signer: &str, k: &SigningKey, event: &Event) -> Envelope {
    let body = Body {
        domain: EVENTS_DOMAIN.to_owned(),
        context: TENANT_A.to_owned(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: signer.to_owned(),
        key: k.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_owned(),
        payload_id: PayloadId::of(RAW, &event.bytes).unwrap(),
        payload_length: event.bytes.len() as u64,
    };
    Envelope::sign(body, event.bytes.clone(), k).unwrap()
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
        GatePolicy::admitting([EVENTS_DOMAIN.to_owned()]),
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

struct MultiAnnPrepare {
    id: HookId,
    ns: &'static str,
    keys: Vec<&'static str>,
}

impl PrepareHook for MultiAnnPrepare {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn namespace(&self) -> &str {
        self.ns
    }
    fn prepare(&self, _input: &PrepareInput<'_>) -> PrepareDecision {
        let annotations = self
            .keys
            .iter()
            .map(|k| Annotation::new(self.ns, *k, b"v".to_vec()).unwrap())
            .collect();
        PrepareDecision::Annotate(annotations)
    }
}

#[test]
fn multi_annotation_prepare_hooks_preserve_hook_and_intra_hook_order() {
    let mut pipeline = AdmissionPipeline::new(
        gate_alice(),
        Arc::new(AlwaysAllow),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    pipeline.register_prepare(Arc::new(MultiAnnPrepare {
        id: HookId::new("h2").unwrap(),
        ns: "ns/two",
        keys: vec!["k2a", "k2b"],
    }));
    pipeline.register_prepare(Arc::new(MultiAnnPrepare {
        id: HookId::new("h1").unwrap(),
        ns: "ns/one",
        keys: vec!["k1a", "k1b"],
    }));
    let admission = EventsAdmission::new(pipeline);
    let alice = key(11);
    let body_bytes: &[u8] = b"committed-body-1";
    let ev_env = signed_event(11, 0, None, Some(body_bytes));
    let env = carrier("alice", &alice, &ev_env);
    let storage = MemStorage::default();
    let mut store = EventStore::open_with(&storage, WaitingLimits::default(), 0).unwrap();
    let outcome = admission
        .admit_with_body(
            &mut store,
            op("op-multi-ann"),
            &env,
            Some(body_bytes),
            &ctx("alice"),
            1_000,
        )
        .unwrap();
    let EventsAdmissionOutcome::Committed { annotations, .. } = outcome else {
        panic!("expected Committed outcome");
    };
    let pairs: Vec<(&str, &str)> = annotations
        .iter()
        .map(|a| (a.namespace(), a.key()))
        .collect();
    assert_eq!(
        pairs,
        vec![
            ("ns/one", "k1a"),
            ("ns/one", "k1b"),
            ("ns/two", "k2a"),
            ("ns/two", "k2b"),
        ]
    );
}

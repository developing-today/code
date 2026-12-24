//! Three-hook partial OutboxHook failure isolation oracle for SyncAdmission::admit_shared
//! (P-ING-02, issue #10192).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    dead_code,
    unused_imports
)]

mod common;

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use common::ingest::MemStorage;
use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, Annotation, FileOperationLedger, FileOutboxJournal, HookId,
    MemoryOperationLedger, MemoryOutboxJournal, OperationId, OperationLedger, OutboxEvent,
    OutboxHook, OutboxJournal, PrepareDecision, PrepareHook, PrepareInput, Reauthorizer,
};
use id::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id::chain::{ChainExt, Event, sign};
use id::event_store::EventStore;
use id::store_traits::SharedEventStore;
use id::sync_admission::{SYNC_DOMAIN, SyncAdmission, SyncAdmissionOutcome};
use id::waiting::WaitingLimits;
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use id_sync::federation::slices::b02_key_revocation::RevocationRegistry;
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

fn carrier_envelope(signer_id: &str, seed: u8, tenant: &str, payload: Vec<u8>) -> Envelope {
    let key = signing_key(seed);
    let body = Body {
        domain: SYNC_DOMAIN.to_string(),
        context: tenant.to_string(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: signer_id.to_string(),
        key: key.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_string(),
        payload_id: PayloadId::of(RAW, &payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    Envelope::sign(body, payload, &key).unwrap()
}

fn context(principal: &str, tenant: &str) -> AdmissionContext {
    AdmissionContext::new(principal, tenant, "admission:write").unwrap()
}

fn op(id: &str) -> OperationId {
    OperationId::new(id).unwrap()
}

fn gate_with_policy(policy: GatePolicy) -> AdmissionGate {
    let mut directory = StaticSignerDirectory::new();
    directory.register("alice", signing_key(11).verifying_key().to_bytes());
    directory.register("bob", signing_key(22).verifying_key().to_bytes());
    AdmissionGate::new(policy, directory, ScopeBindingAuthorizer)
}

fn gate() -> AdmissionGate {
    gate_with_policy(GatePolicy::admitting([SYNC_DOMAIN.to_string()]))
}

struct AllowReauth {
    calls: Arc<AtomicUsize>,
    deny: Arc<AtomicBool>,
}

impl AllowReauth {
    fn allowing() -> Arc<Self> {
        Arc::new(Self {
            calls: Arc::new(AtomicUsize::new(0)),
            deny: Arc::new(AtomicBool::new(false)),
        })
    }
}

impl Reauthorizer for AllowReauth {
    fn policy_epoch(&self) -> u64 {
        3
    }

    fn reauthorize(
        &self,
        _receipt: &AdmissionReceipt,
        _context: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if self.deny.load(Ordering::SeqCst) {
            Err(AdmissionRejection::Policy {
                problem: "revoked at policy epoch".to_string(),
            })
        } else {
            Ok(())
        }
    }
}

struct FlakyOutbox {
    id: HookId,
    prio: i32,
    fail: bool,
    delivered: Arc<Mutex<Vec<String>>>,
}

impl OutboxHook for FlakyOutbox {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn priority(&self) -> i32 {
        self.prio
    }
    fn deliver(&self, _event: &OutboxEvent) -> Result<(), String> {
        if self.fail {
            Err(format!("transient failure in {}", self.id.as_str()))
        } else {
            self.delivered
                .lock()
                .unwrap()
                .push(self.id.as_str().to_string());
            Ok(())
        }
    }
}

#[test]
fn middle_outbox_hook_failure_leaves_only_middle_pending() {
    let delivered = Arc::new(Mutex::new(Vec::new()));
    let mut pipeline = AdmissionPipeline::new(
        gate(),
        AllowReauth::allowing(),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    for (id, prio, fail) in [("h1", 1, false), ("h2", 2, true), ("h3", 3, false)] {
        pipeline.register_outbox(Arc::new(FlakyOutbox {
            id: HookId::new(id).unwrap(),
            prio,
            fail,
            delivered: delivered.clone(),
        }));
    }
    let storage = MemStorage::default();
    let raw_store = EventStore::open_with(&storage, WaitingLimits::default(), 0).unwrap();
    let shared = SharedEventStore::new(raw_store);
    let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
    let admission = SyncAdmission::new(pipeline, revocations.clone());
    let event = signed_event(11, 0, None);
    let env = carrier_envelope("alice", 11, TENANT_A, event.bytes.clone());
    let res = admission
        .admit_shared(
            &shared,
            op("op-partial-outbox"),
            &env,
            &context("alice", TENANT_A),
            1000,
        )
        .unwrap();
    match res {
        SyncAdmissionOutcome::Committed { pending_outbox, .. } => {
            let pending: Vec<&str> = pending_outbox.iter().map(HookId::as_str).collect();
            assert_eq!(pending, vec!["h2"]);
        }
        SyncAdmissionOutcome::AlreadyCommitted { .. } => panic!("expected fresh commit"),
    }
    assert_eq!(*delivered.lock().unwrap(), vec!["h1", "h3"]);
    assert!(
        shared
            .read(|s| Ok(s.event_by_id(&event.id)))
            .unwrap()
            .unwrap()
            .is_some()
    );
}

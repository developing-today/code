//! Multi-hook deterministic ordering, prepare veto, annotation
//! propagation, and outbox retry oracles for `EventsAdmission`
//! (P-WR-02, issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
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

struct AlwaysOk;
impl Reauthorizer for AlwaysOk {
    fn policy_epoch(&self) -> u64 {
        2
    }
    fn reauthorize(
        &self,
        _receipt: &AdmissionReceipt,
        _context: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        Ok(())
    }
}

struct AnnotatePrepare {
    id: HookId,
    ns: &'static str,
    order: Arc<Mutex<Vec<String>>>,
}

impl PrepareHook for AnnotatePrepare {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn namespace(&self) -> &str {
        self.ns
    }
    fn prepare(&self, _input: &PrepareInput<'_>) -> PrepareDecision {
        self.order
            .lock()
            .unwrap()
            .push(self.id.as_str().to_string());
        let ann = Annotation::new(self.ns, "hook", self.id.as_str().as_bytes().to_vec()).unwrap();
        PrepareDecision::Annotate(vec![ann])
    }
}

struct VetoPrepare {
    id: HookId,
}

impl PrepareHook for VetoPrepare {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn namespace(&self) -> &str {
        "ns/veto"
    }
    fn prepare(&self, _input: &PrepareInput<'_>) -> PrepareDecision {
        PrepareDecision::Veto {
            reason: "blocked by policy hook".to_string(),
        }
    }
}

struct FlakyOutbox {
    id: HookId,
    fail: Arc<AtomicBool>,
    deliveries: Arc<AtomicUsize>,
}

impl OutboxHook for FlakyOutbox {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn deliver(&self, _event: &OutboxEvent) -> Result<(), String> {
        if self.fail.load(Ordering::SeqCst) {
            Err("transient outbox failure".to_string())
        } else {
            self.deliveries.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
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

fn carrier(event: &Event) -> Envelope {
    let k = key(11);
    let body = Body {
        domain: EVENTS_DOMAIN.to_string(),
        context: TENANT_A.to_string(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: "alice".to_string(),
        key: k.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_string(),
        payload_id: PayloadId::of(RAW, &event.bytes).unwrap(),
        payload_length: event.bytes.len() as u64,
    };
    Envelope::sign(body, event.bytes.clone(), &k).unwrap()
}

fn gate() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([EVENTS_DOMAIN.to_string()]),
        dir,
        ScopeBindingAuthorizer,
    )
}

fn ctx() -> AdmissionContext {
    AdmissionContext::new("alice", TENANT_A, "admission:write").unwrap()
}

#[test]
fn prepare_hooks_execute_in_deterministic_id_order_and_outbox_retries_cleanly() {
    let order = Arc::new(Mutex::new(Vec::new()));
    let fail_outbox = Arc::new(AtomicBool::new(true));
    let deliveries = Arc::new(AtomicUsize::new(0));

    let mut pipeline = AdmissionPipeline::new(
        gate(),
        Arc::new(AlwaysOk),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    // Register out of alphabetical order: z, a, m.
    pipeline.register_prepare(Arc::new(AnnotatePrepare {
        id: HookId::new("z").unwrap(),
        ns: "ns/z",
        order: order.clone(),
    }));
    pipeline.register_prepare(Arc::new(AnnotatePrepare {
        id: HookId::new("a").unwrap(),
        ns: "ns/a",
        order: order.clone(),
    }));
    pipeline.register_prepare(Arc::new(AnnotatePrepare {
        id: HookId::new("m").unwrap(),
        ns: "ns/m",
        order: order.clone(),
    }));
    pipeline.register_outbox(Arc::new(FlakyOutbox {
        id: HookId::new("notify").unwrap(),
        fail: fail_outbox.clone(),
        deliveries: deliveries.clone(),
    }));

    let adm = EventsAdmission::new(pipeline);
    let storage = MemStorage::default();
    let mut store = EventStore::open_with(&storage, WaitingLimits::default(), 0).unwrap();
    let ev = signed_event(11, 0, None);
    let env = carrier(&ev);

    let out = adm
        .admit(
            &mut store,
            OperationId::new("op-hooks-1").unwrap(),
            &env,
            &ctx(),
            0,
        )
        .unwrap();
    let EventsAdmissionOutcome::Committed {
        annotations,
        pending_outbox,
        ingest,
        ..
    } = out
    else {
        panic!("expected Committed even when outbox fails transiently");
    };
    assert!(matches!(ingest, Ingest::Accepted { .. }));
    assert_eq!(*order.lock().unwrap(), ["a", "m", "z"]);
    assert_eq!(annotations.len(), 3);
    assert_eq!(pending_outbox.len(), 1);
    assert_eq!(deliveries.load(Ordering::SeqCst), 0);

    // Clearing the transient failure and retrying drains the pending outbox.
    fail_outbox.store(false, Ordering::SeqCst);
    let remaining = adm.pipeline().retry_outbox().unwrap();
    assert!(remaining.is_empty());
    assert_eq!(deliveries.load(Ordering::SeqCst), 1);
}

#[test]
fn prepare_veto_blocks_store_commit_and_outbox() {
    let deliveries = Arc::new(AtomicUsize::new(0));
    let mut pipeline = AdmissionPipeline::new(
        gate(),
        Arc::new(AlwaysOk),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    pipeline.register_prepare(Arc::new(VetoPrepare {
        id: HookId::new("veto").unwrap(),
    }));
    pipeline.register_outbox(Arc::new(FlakyOutbox {
        id: HookId::new("notify").unwrap(),
        fail: Arc::new(AtomicBool::new(false)),
        deliveries: deliveries.clone(),
    }));

    let adm = EventsAdmission::new(pipeline);
    let storage = MemStorage::default();
    let mut store = EventStore::open_with(&storage, WaitingLimits::default(), 0).unwrap();
    let ev = signed_event(11, 0, None);
    let env = carrier(&ev);

    let err = adm
        .admit(
            &mut store,
            OperationId::new("op-veto").unwrap(),
            &env,
            &ctx(),
            0,
        )
        .unwrap_err();
    assert_eq!(err.stage(), "prepare");
    assert_eq!(deliveries.load(Ordering::SeqCst), 0);
    assert!(store.event_by_id(&ev.id).unwrap().is_none());
}

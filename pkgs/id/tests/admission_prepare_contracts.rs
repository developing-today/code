//! Prepare-hook contract enforcement oracles: namespace isolation,
//! read-only annotation visibility across ordered hooks, and veto
//! short-circuiting (issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, Annotation, HookId, MemoryOperationLedger, MemoryOutboxJournal,
    OperationId, PipelineOutcome, PrepareDecision, PrepareHook, PrepareInput, Reauthorizer,
};
use id::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const DOMAIN: &str = "id/prepare-contracts/test";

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

struct ForeignNamespaceHook {
    id: HookId,
}

impl PrepareHook for ForeignNamespaceHook {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn namespace(&self) -> &str {
        "ns/mine"
    }
    fn prepare(&self, _input: &PrepareInput<'_>) -> PrepareDecision {
        // Contract violation: emits annotation under a namespace it does not own.
        let bad = Annotation::new("ns/foreign", "k", b"v".to_vec()).unwrap();
        PrepareDecision::Annotate(vec![bad])
    }
}

struct FirstAnnotateHook {
    id: HookId,
}

impl PrepareHook for FirstAnnotateHook {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn namespace(&self) -> &str {
        "ns/first"
    }
    fn prepare(&self, _input: &PrepareInput<'_>) -> PrepareDecision {
        let ann = Annotation::new("ns/first", "seen", b"yes".to_vec()).unwrap();
        PrepareDecision::Annotate(vec![ann])
    }
}

struct SecondReaderHook {
    id: HookId,
    observed_count: Arc<Mutex<usize>>,
}

impl PrepareHook for SecondReaderHook {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn namespace(&self) -> &str {
        "ns/second"
    }
    fn prepare(&self, input: &PrepareInput<'_>) -> PrepareDecision {
        *self.observed_count.lock().unwrap() = input.annotations.len();
        PrepareDecision::Proceed
    }
}

struct VetoHook {
    id: HookId,
}

impl PrepareHook for VetoHook {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn namespace(&self) -> &str {
        "ns/veto"
    }
    fn prepare(&self, _input: &PrepareInput<'_>) -> PrepareDecision {
        PrepareDecision::Veto {
            reason: "stop".to_string(),
        }
    }
}

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn gate() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([DOMAIN.to_string()]),
        dir,
        ScopeBindingAuthorizer,
    )
}

fn ctx() -> AdmissionContext {
    AdmissionContext::new("alice", "tenant-a", "admission:write").unwrap()
}

fn carrier(payload: &[u8]) -> Envelope {
    let k = key(11);
    let body = Body {
        domain: DOMAIN.to_string(),
        context: "tenant-a".to_string(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: "alice".to_string(),
        key: k.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_string(),
        payload_id: PayloadId::of(RAW, payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    Envelope::sign(body, payload.to_vec(), &k).unwrap()
}

#[test]
fn foreign_namespace_annotation_is_rejected_before_commit() {
    let mut p = AdmissionPipeline::new(
        gate(),
        Arc::new(AlwaysOk),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    p.register_prepare(Arc::new(ForeignNamespaceHook {
        id: HookId::new("bad").unwrap(),
    }));
    let commits = AtomicUsize::new(0);
    let err = p
        .run(
            OperationId::new("op-ns").unwrap(),
            &carrier(b"x"),
            &ctx(),
            |_| {
                commits.fetch_add(1, Ordering::SeqCst);
                Ok(())
            },
        )
        .unwrap_err();
    assert_eq!(err.stage(), "prepare");
    assert_eq!(commits.load(Ordering::SeqCst), 0);
}

#[test]
fn later_prepare_hook_sees_earlier_annotations_and_veto_short_circuits() {
    let observed = Arc::new(Mutex::new(0));
    let mut p = AdmissionPipeline::new(
        gate(),
        Arc::new(AlwaysOk),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    p.register_prepare(Arc::new(SecondReaderHook {
        id: HookId::new("b-second").unwrap(),
        observed_count: observed.clone(),
    }));
    p.register_prepare(Arc::new(FirstAnnotateHook {
        id: HookId::new("a-first").unwrap(),
    }));

    let out = p
        .run(
            OperationId::new("op-chain").unwrap(),
            &carrier(b"x"),
            &ctx(),
            |_| Ok(()),
        )
        .unwrap();
    let PipelineOutcome::Committed { annotations, .. } = out else {
        panic!("expected Committed");
    };
    assert_eq!(annotations.len(), 1);
    assert_eq!(*observed.lock().unwrap(), 1);

    // Veto on hook "a-veto" short-circuits before "b-second" runs.
    let observed_after_veto = Arc::new(Mutex::new(99));
    let mut p2 = AdmissionPipeline::new(
        gate(),
        Arc::new(AlwaysOk),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    p2.register_prepare(Arc::new(VetoHook {
        id: HookId::new("a-veto").unwrap(),
    }));
    p2.register_prepare(Arc::new(SecondReaderHook {
        id: HookId::new("b-second").unwrap(),
        observed_count: observed_after_veto.clone(),
    }));
    let err = p2
        .run(
            OperationId::new("op-short").unwrap(),
            &carrier(b"x"),
            &ctx(),
            |_| Ok(()),
        )
        .unwrap_err();
    assert_eq!(err.stage(), "prepare");
    assert_eq!(
        *observed_after_veto.lock().unwrap(),
        99,
        "subsequent prepare hook must not run after veto"
    );
}

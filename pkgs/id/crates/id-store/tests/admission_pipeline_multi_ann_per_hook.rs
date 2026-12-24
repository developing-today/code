//! Multi-annotation PrepareHook ordering oracle for `AdmissionPipeline::run` (issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::atomic::{AtomicUsize, Ordering};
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
    OutboxEvent, OutboxHook, PipelineOutcome, PrepareDecision, PrepareHook, PrepareInput,
    Reauthorizer,
};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const DOMAIN: &str = "id/pipeline/oracle";
const TENANT_A: &str = "tenant-a";

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn carrier(signer: &str, k: &SigningKey, payload: &[u8]) -> Envelope {
    let body = Body {
        domain: DOMAIN.to_owned(),
        context: TENANT_A.to_owned(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: signer.to_owned(),
        key: k.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_owned(),
        payload_id: PayloadId::of(RAW, payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    Envelope::sign(body, payload.to_vec(), k).unwrap()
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
        GatePolicy::admitting([DOMAIN.to_owned()]),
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
    let alice = key(11);
    let c = ctx("alice");
    let env = carrier("alice", &alice, b"payload-1");
    let res = pipeline.run(op("op-multi-ann"), &env, &c, |_c| Ok(()));
    let PipelineOutcome::Committed { annotations, .. } = res.unwrap() else {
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

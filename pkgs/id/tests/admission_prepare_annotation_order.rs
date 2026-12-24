//! Deterministic multi-hook annotation ordering oracle (issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, Annotation, HookId, MemoryOperationLedger, MemoryOutboxJournal, OperationId,
    PipelineOutcome, PrepareDecision, PrepareHook, PrepareInput, Reauthorizer,
};
use id::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const DOMAIN: &str = "id/ann-order/test";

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

struct MultiAnnHook {
    id: HookId,
    ns: &'static str,
}

impl PrepareHook for MultiAnnHook {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn namespace(&self) -> &str {
        self.ns
    }
    fn prepare(&self, _input: &PrepareInput<'_>) -> PrepareDecision {
        PrepareDecision::Annotate(vec![
            Annotation::new(self.ns, "first", b"1".to_vec()).unwrap(),
            Annotation::new(self.ns, "second", b"2".to_vec()).unwrap(),
        ])
    }
}

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

#[test]
fn annotations_from_four_hooks_preserve_hook_id_and_emission_order() {
    let mut dir = StaticSignerDirectory::new();
    let k = key(11);
    dir.register("alice", k.verifying_key().to_bytes());
    let gate = AdmissionGate::new(
        GatePolicy::admitting([DOMAIN.to_string()]),
        dir,
        ScopeBindingAuthorizer,
    );
    let mut p = AdmissionPipeline::new(
        gate,
        Arc::new(AlwaysOk),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    for (id, ns) in [("d", "ns/d"), ("b", "ns/b"), ("c", "ns/c"), ("a", "ns/a")] {
        p.register_prepare(Arc::new(MultiAnnHook {
            id: HookId::new(id).unwrap(),
            ns,
        }));
    }

    let body = Body {
        domain: DOMAIN.to_string(),
        context: "tenant-a".to_string(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: "alice".to_string(),
        key: k.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_string(),
        payload_id: PayloadId::of(RAW, b"x").unwrap(),
        payload_length: 1,
    };
    let env = Envelope::sign(body, b"x".to_vec(), &k).unwrap();
    let ctx = AdmissionContext::new("alice", "tenant-a", "admission:write").unwrap();
    let out = p
        .run(
            OperationId::new("op-ann-4").unwrap(),
            &env,
            &ctx,
            |_| Ok(()),
        )
        .unwrap();
    let PipelineOutcome::Committed { annotations, .. } = out else {
        panic!("expected Committed");
    };
    let pairs: Vec<(&str, &str)> = annotations
        .iter()
        .map(|a| (a.namespace(), a.key()))
        .collect();
    assert_eq!(
        pairs,
        [
            ("ns/a", "first"),
            ("ns/a", "second"),
            ("ns/b", "first"),
            ("ns/b", "second"),
            ("ns/c", "first"),
            ("ns/c", "second"),
            ("ns/d", "first"),
            ("ns/d", "second"),
        ]
    );
}

//! Multi-hook `FollowUpSink` collection and independent submission oracle
//! (issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, HookId, MemoryOperationLedger, MemoryOutboxJournal, OperationId,
    PipelineOutcome, PrepareDecision, PrepareHook, PrepareInput, Reauthorizer,
};
use id::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const DOMAIN: &str = "id/followup-multi/test";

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

struct QueueHook {
    id: HookId,
    ns: &'static str,
    child_op: OperationId,
    child_env: Envelope,
}

impl PrepareHook for QueueHook {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn namespace(&self) -> &str {
        self.ns
    }
    fn prepare(&self, input: &PrepareInput<'_>) -> PrepareDecision {
        if input.operation_id.as_str() == "op-root" {
            input
                .follow_ups
                .request(self.child_op.clone(), self.child_env.clone());
        }
        PrepareDecision::Proceed
    }
}

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn carrier(k: &SigningKey, payload: &[u8]) -> Envelope {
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
    Envelope::sign(body, payload.to_vec(), k).unwrap()
}

#[test]
fn follow_ups_from_multiple_hooks_preserve_order_and_commit_independently() {
    let k = key(11);
    let mut dir = StaticSignerDirectory::new();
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
    p.register_prepare(Arc::new(QueueHook {
        id: HookId::new("h2").unwrap(),
        ns: "ns/h2",
        child_op: OperationId::new("op-child-2").unwrap(),
        child_env: carrier(&k, b"child-2"),
    }));
    p.register_prepare(Arc::new(QueueHook {
        id: HookId::new("h1").unwrap(),
        ns: "ns/h1",
        child_op: OperationId::new("op-child-1").unwrap(),
        child_env: carrier(&k, b"child-1"),
    }));

    let ctx = AdmissionContext::new("alice", "tenant-a", "admission:write").unwrap();
    let out = p
        .run(
            OperationId::new("op-root").unwrap(),
            &carrier(&k, b"root"),
            &ctx,
            |_| Ok(()),
        )
        .unwrap();
    let PipelineOutcome::Committed { follow_ups, .. } = out else {
        panic!("expected Committed");
    };
    let ids: Vec<&str> = follow_ups.iter().map(|q| q.operation_id.as_str()).collect();
    assert_eq!(ids, ["op-child-1", "op-child-2"]);

    // Submitting each queued follow-up as a fresh pipeline run succeeds cleanly.
    for q in follow_ups {
        let child_out = p
            .run(q.operation_id, &q.envelope, &ctx, |_| Ok(()))
            .unwrap();
        assert!(matches!(child_out, PipelineOutcome::Committed { .. }));
    }
}

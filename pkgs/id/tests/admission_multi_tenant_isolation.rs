//! Multi-tenant scope isolation oracles for `AdmissionPipeline`
//! (issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, MemoryOperationLedger, MemoryOutboxJournal, OperationId, PipelineOutcome,
    Reauthorizer,
};
use id::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const DOMAIN: &str = "id/tenant-iso/test";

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

fn gate() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([DOMAIN.to_string()]),
        dir,
        ScopeBindingAuthorizer,
    )
}

fn carrier(tenant: &str, payload: &[u8]) -> Envelope {
    let k = key(11);
    let body = Body {
        domain: DOMAIN.to_string(),
        context: tenant.to_string(),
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
fn cross_tenant_presentation_is_refused_and_independent_tenants_commit_cleanly() {
    let p = AdmissionPipeline::new(
        gate(),
        Arc::new(AlwaysOk),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    let ctx_a = AdmissionContext::new("alice", "tenant-a", "admission:write").unwrap();
    let ctx_b = AdmissionContext::new("alice", "tenant-b", "admission:write").unwrap();
    let env_a = carrier("tenant-a", b"same-payload");
    let env_b = carrier("tenant-b", b"same-payload");

    // Cross-tenant refusal both ways.
    assert_eq!(
        p.run(OperationId::new("op-xa").unwrap(), &env_a, &ctx_b, |_| Ok(
            ()
        ))
        .unwrap_err()
        .class(),
        "unauthorized"
    );
    assert_eq!(
        p.run(OperationId::new("op-xb").unwrap(), &env_b, &ctx_a, |_| Ok(
            ()
        ))
        .unwrap_err()
        .class(),
        "unauthorized"
    );

    // Independent tenant operations commit with distinct receipts.
    let out_a = p
        .run(
            OperationId::new("op-a").unwrap(),
            &env_a,
            &ctx_a,
            |_| Ok(()),
        )
        .unwrap();
    let out_b = p
        .run(
            OperationId::new("op-b").unwrap(),
            &env_b,
            &ctx_b,
            |_| Ok(()),
        )
        .unwrap();
    let (
        PipelineOutcome::Committed { receipt: ra, .. },
        PipelineOutcome::Committed { receipt: rb, .. },
    ) = (out_a, out_b)
    else {
        panic!("expected both Committed");
    };
    assert_eq!(ra.tenant_scope(), "tenant-a");
    assert_eq!(rb.tenant_scope(), "tenant-b");
    assert_ne!(ra.envelope_id(), rb.envelope_id());
}

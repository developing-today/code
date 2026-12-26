//! ABI.md drift audit (2026-12-26T19:04:58Z, base 5d780b97e6da): pure safe Rust
//! integration test for `MetaProtocolAdmission` empty `GatePolicy` allowlist;
//! zero FFI exports, host shims, or Roc platform bindings. No drift against
//! `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-web-wasm/ABI.md`,
//! or `pkgs/id/examples/roc-stdio/platform.roc` (Refs #20792, Refs #20785).
//!
//! Empty GatePolicy allowlist oracle for MetaProtocolAdmission
//! (P-ING-03, issue #10192).
//!
//! Production contract (id-core `GatePolicy::admitting` / `admits_domain`,
//! and `GatePolicy::default`): an EMPTY admitted-domain set admits every
//! domain — it is not a deny-all policy. This oracle pins that contract for
//! the meta-protocol carrier: an empty allowlist admits the request, the
//! prepare hook runs, and the commit step runs. (Integrator fix, lane
//! W2-B 2026-12-07: the published series expected a gate refusal, which
//! contradicts the documented production contract and the main-branch
//! test `default_policy_admits_any_domain_within_the_default_budget`.)

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    dead_code,
    unused_imports
)]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, HookId, MemoryOperationLedger, MemoryOutboxJournal, OperationId,
    OutboxEvent, OutboxHook, PrepareDecision, PrepareHook, PrepareInput, Reauthorizer,
};
use id::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use id_sync::protocol::{
    META_PROTOCOL_DOMAIN, MetaProtocolAdmission, MetaProtocolAdmissionOutcome, MetaRequest,
};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const TENANT_A: &str = "tenant-a";

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn carrier(signer: &str, k: &SigningKey, payload: Vec<u8>) -> Envelope {
    let body = Body {
        domain: META_PROTOCOL_DOMAIN.to_string(),
        context: TENANT_A.to_string(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: signer.to_string(),
        key: k.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_string(),
        payload_id: PayloadId::of(RAW, &payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    Envelope::sign(body, payload, k).unwrap()
}

fn ctx() -> AdmissionContext {
    AdmissionContext::new("alice", TENANT_A, "admission:write").unwrap()
}

fn gate() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([META_PROTOCOL_DOMAIN.to_string()]),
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

struct ProbePrepare(HookId, Arc<AtomicUsize>);
impl PrepareHook for ProbePrepare {
    fn id(&self) -> &HookId {
        &self.0
    }
    fn namespace(&self) -> &str {
        "ns/probe"
    }
    fn prepare(&self, _input: &PrepareInput<'_>) -> PrepareDecision {
        self.1.fetch_add(1, Ordering::SeqCst);
        PrepareDecision::Proceed
    }
}

#[test]
fn empty_domain_policy_admits_meta_request_through_hooks() {
    let prep = Arc::new(AtomicUsize::new(0));
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    let empty_policy_gate = AdmissionGate::new(
        GatePolicy::admitting(std::iter::empty::<String>()),
        dir,
        ScopeBindingAuthorizer,
    );
    let mut pipeline = AdmissionPipeline::new(
        empty_policy_gate,
        Arc::new(AllowReauth),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    pipeline.register_prepare(Arc::new(ProbePrepare(
        HookId::new("p1").unwrap(),
        prep.clone(),
    )));
    let admission = MetaProtocolAdmission::new(pipeline);

    let alice = key(11);
    let env = carrier(
        "alice",
        &alice,
        postcard::to_allocvec(&MetaRequest::List).unwrap(),
    );
    let commits = AtomicUsize::new(0);
    let outcome = admission
        .admit_request(
            OperationId::new("mp-empty-pol-1").unwrap(),
            &env,
            &ctx(),
            |_| {
                commits.fetch_add(1, Ordering::SeqCst);
                Ok(())
            },
        )
        .unwrap();
    assert!(matches!(
        outcome,
        MetaProtocolAdmissionOutcome::Committed { .. }
    ));
    assert_eq!(prep.load(Ordering::SeqCst), 1);
    assert_eq!(commits.load(Ordering::SeqCst), 1);
}

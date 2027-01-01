//! Annotation namespace isolation and ordering oracle for MetaProtocolAdmission
//! (P-ING-03, issue #10192).
//!
//! ABI boundary note (Refs #20792, Refs #20785): This host-side integration
//! test executes strictly above the Roc guest ABI boundaries documented in
//! `pkgs/id/examples/roc-world/ABI.md` (`pkgs/id/examples/roc-world/platform.roc`),
//! `pkgs/id/examples/roc-web-wasm/ABI.md` (`pkgs/id/examples/roc-web-wasm/platform.roc`),
//! and `pkgs/id/examples/roc-stdio/platform.roc`; it defines no `extern "C"`,
//! `roc_fx_*`, or `#[no_mangle]` FFI exports.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, Annotation, HookId, MemoryOperationLedger, MemoryOutboxJournal, OpState,
    OperationId, OperationLedger, PrepareDecision, PrepareHook, PrepareInput, Reauthorizer,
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

fn ctx(principal: &str) -> AdmissionContext {
    AdmissionContext::new(principal, TENANT_A, "admission:write").unwrap()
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

struct AnnotatingPrepare {
    id: HookId,
    registered_ns: &'static str,
    emitted_ns: &'static str,
    key: &'static str,
    val: &'static [u8],
}

impl PrepareHook for AnnotatingPrepare {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn namespace(&self) -> &str {
        self.registered_ns
    }
    fn prepare(&self, _input: &PrepareInput<'_>) -> PrepareDecision {
        PrepareDecision::Annotate(vec![
            Annotation::new(self.emitted_ns, self.key, self.val.to_vec()).unwrap(),
        ])
    }
}

#[test]
fn meta_foreign_annotation_namespace_refused_before_commit() {
    let ledger = Arc::new(MemoryOperationLedger::new());
    let mut pipeline = AdmissionPipeline::new(
        gate(),
        Arc::new(AllowReauth),
        ledger.clone(),
        Arc::new(MemoryOutboxJournal::new()),
    );
    pipeline.register_prepare(Arc::new(AnnotatingPrepare {
        id: HookId::new("meta-bad-ns").unwrap(),
        registered_ns: "ns/meta-own",
        emitted_ns: "ns/meta-foreign",
        key: "tag",
        val: b"spoofed",
    }));

    let admission = MetaProtocolAdmission::new(pipeline);
    let alice = key(11);
    let env = carrier(
        "alice",
        &alice,
        postcard::to_allocvec(&MetaRequest::List).unwrap(),
    );
    let op_id = OperationId::new("meta-bad-ns-1").unwrap();
    let commits = AtomicUsize::new(0);
    let err = admission
        .admit_request(op_id.clone(), &env, &ctx("alice"), |_| {
            commits.fetch_add(1, Ordering::SeqCst);
            Ok(())
        })
        .unwrap_err();
    assert_eq!(err.stage(), "prepare");
    assert_eq!(err.class(), "hook_contract");
    assert_eq!(commits.load(Ordering::SeqCst), 0);
    // The pipeline records the operation in the ledger before prepare
    // hooks run; a hook-contract refusal aborts before commit without
    // rejecting the operation, so the entry rests Admitted (resumable),
    // per the production contract in id-store's admission pipeline.
    let entry = ledger
        .entry(&op_id)
        .expect("refused operation is recorded in the ledger");
    assert_eq!(entry.state, OpState::Admitted);
}

#[test]
fn meta_valid_multi_namespace_annotations_preserved_in_hook_order() {
    let mut pipeline = AdmissionPipeline::new(
        gate(),
        Arc::new(AllowReauth),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    pipeline.register_prepare(Arc::new(AnnotatingPrepare {
        id: HookId::new("b-hook").unwrap(),
        registered_ns: "ns/second",
        emitted_ns: "ns/second",
        key: "k2",
        val: b"v2",
    }));
    pipeline.register_prepare(Arc::new(AnnotatingPrepare {
        id: HookId::new("a-hook").unwrap(),
        registered_ns: "ns/first",
        emitted_ns: "ns/first",
        key: "k1",
        val: b"v1",
    }));

    let admission = MetaProtocolAdmission::new(pipeline);
    let alice = key(11);
    let env = carrier(
        "alice",
        &alice,
        postcard::to_allocvec(&MetaRequest::List).unwrap(),
    );
    let outcome = admission
        .admit_request(
            OperationId::new("meta-good-ns-1").unwrap(),
            &env,
            &ctx("alice"),
            |_| Ok(()),
        )
        .unwrap();
    let MetaProtocolAdmissionOutcome::Committed { annotations, .. } = outcome else {
        panic!("expected Committed");
    };
    assert_eq!(annotations.len(), 2);
    assert_eq!(annotations[0].namespace(), "ns/first");
    assert_eq!(annotations[0].key(), "k1");
    assert_eq!(annotations[0].value(), b"v1");
    assert_eq!(annotations[1].namespace(), "ns/second");
    assert_eq!(annotations[1].key(), "k2");
    assert_eq!(annotations[1].value(), b"v2");
}

//! Body.subject ContentId separation oracle for HostedImportAdmission
//! (P-ING-05, issue #10192).
//!
//! ABI drift-audit scope (Run 231, 2026-12-31T20:18:27Z):
//! Audited against `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`, and
//! `pkgs/id/examples/roc-stdio/platform.roc` at `15a61b64e1b3`.
//! This file is a pure Rust `id` hosted-import subject field-separation test suite with no FFI exports,
//! host shims, or Roc platform bindings; zero ABI drift found (Refs #20792, Refs #20785).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    dead_code,
    unused_imports
)]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, Annotation, HookId, MAX_ANNOTATION_BYTES_PER_HOOK, MAX_ANNOTATIONS_PER_HOOK,
    MemoryOperationLedger, MemoryOutboxJournal, OperationId, OperationLedger, OutboxEvent,
    OutboxHook, PrepareDecision, PrepareHook, PrepareInput, Reauthorizer,
};
use id::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id::chain::{ChainExt, sign as chain_sign};
use id::documents::DocumentRef;
use id::hosted_binding::HostedBindingService;
use id::hosted_export::{
    ExportBlob, ExportObject, HOSTED_IMPORT_DOMAIN, HostedExport, HostedImportAdmission,
    HostedImportAdmissionOutcome, build_export,
};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use p2panda_core::SigningKey as ChainSigningKey;

const RAW: HashProfile = HashProfile::RawBlake3_256;
const TENANT_A: &str = "tenant-a";
const SUB: &str = "google-subject-b17";
const CREATED: &str = "2026-12-07T00:00:00Z";

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn sample_export(user_seed: u8, export_id: &str) -> HostedExport {
    let mut svc = HostedBindingService::with_seed("hosted.example", [9u8; 32]);
    let root = signing_key(user_seed);
    svc.signup_account(SUB, None, "free").unwrap();
    let binding = svc
        .complete_browser_ceremony(SUB, &root, Some(false))
        .unwrap();

    let content = format!("hosted b17 payload {export_id}").into_bytes();
    let blob = ExportBlob::new(content.clone());
    let doc = DocumentRef::for_bytes("text/plain", &content).unwrap();
    let ext = ChainExt {
        kind: "document.put".to_owned(),
        group: None,
        after: Vec::new(),
        tag: None,
        document: Some(doc),
        removes: None,
        note: None,
        link: None,
        checkpoint: None,
        rotation: None,
        chat: None,
        anchor: None,
        thread: None,
    };
    let chain_key = ChainSigningKey::from_bytes(&root.to_bytes());
    let event = chain_sign(&chain_key, 0, None, None, ext).unwrap();
    let object = ExportObject::from_envelope(event.bytes, vec![blob.hash.clone()]).unwrap();

    build_export(
        &svc,
        &binding,
        Vec::new(),
        vec![object],
        vec![blob],
        Some(&root),
        export_id,
        CREATED,
    )
}

fn carrier_full(
    domain: &str,
    signer_id: &str,
    key: &SigningKey,
    subject: Option<ContentId>,
    payload: Vec<u8>,
) -> Envelope {
    let body = Body {
        domain: domain.to_string(),
        context: TENANT_A.to_string(),
        subject,
        graph: None,
        predecessor: None,
        signer_id: signer_id.to_string(),
        key: key.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_string(),
        payload_id: PayloadId::of(RAW, &payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    Envelope::sign(body, payload, key).unwrap()
}

fn carrier_envelope(signer_id: &str, key: &SigningKey, payload: Vec<u8>) -> Envelope {
    carrier_full(HOSTED_IMPORT_DOMAIN, signer_id, key, None, payload)
}

fn ctx() -> AdmissionContext {
    AdmissionContext::new("alice", TENANT_A, "admission:write").unwrap()
}

fn gate() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", signing_key(21).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([HOSTED_IMPORT_DOMAIN.to_string()]),
        dir,
        ScopeBindingAuthorizer,
    )
}

fn gate_with_budget(max_bytes: u64) -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", signing_key(21).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([HOSTED_IMPORT_DOMAIN.to_string()]).with_max_payload_bytes(max_bytes),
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
        _r: &AdmissionReceipt,
        _c: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        Ok(())
    }
}

#[test]
fn hosted_distinct_body_subjects_produce_distinct_envelopes_and_refuse_rebind() {
    let admission = HostedImportAdmission::new(AdmissionPipeline::new(
        gate(),
        Arc::new(AllowReauth),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    ));
    let alice = signing_key(21);
    let payload = serde_json::to_vec(&sample_export(21, "exp-subj-1")).unwrap();
    let env_a = carrier_full(
        HOSTED_IMPORT_DOMAIN,
        "alice",
        &alice,
        Some(ContentId::of_bytes(RAW, b"hosted-subject-a").unwrap()),
        payload.clone(),
    );
    let env_b = carrier_full(
        HOSTED_IMPORT_DOMAIN,
        "alice",
        &alice,
        Some(ContentId::of_bytes(RAW, b"hosted-subject-b").unwrap()),
        payload,
    );

    let HostedImportAdmissionOutcome::Committed { receipt: r1, .. } = admission
        .admit_import(
            OperationId::new("hi-subj-1").unwrap(),
            &env_a,
            false,
            &ctx(),
            |_e, _v| Ok(()),
        )
        .unwrap()
    else {
        panic!("expected Committed");
    };

    let err = admission
        .admit_import(
            OperationId::new("hi-subj-1").unwrap(),
            &env_b,
            false,
            &ctx(),
            |_e, _v| Ok(()),
        )
        .unwrap_err();
    assert_eq!(err.stage(), "replay");
    assert_eq!(err.class(), "replay");

    let HostedImportAdmissionOutcome::Committed { receipt: r2, .. } = admission
        .admit_import(
            OperationId::new("hi-subj-2").unwrap(),
            &env_b,
            false,
            &ctx(),
            |_e, _v| Ok(()),
        )
        .unwrap()
    else {
        panic!("expected Committed");
    };
    assert_ne!(r1.envelope_id(), r2.envelope_id());
}

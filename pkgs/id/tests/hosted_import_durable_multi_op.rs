//! 6-op durable restart mixed replay/new/rebind oracle for HostedImportAdmission
//! (P-ING-05, issue #10192).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    dead_code,
    unused_imports
)]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, HookId, MemoryOperationLedger, MemoryOutboxJournal, OperationId,
    OutboxEvent, OutboxHook, PrepareDecision, PrepareHook, PrepareInput, Reauthorizer,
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
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, EnvelopeId, PayloadId, SUITE_ED25519};
use p2panda_core::SigningKey as ChainSigningKey;

const RAW: HashProfile = HashProfile::RawBlake3_256;
const TENANT_A: &str = "tenant-a";
const SUB: &str = "google-subject-b15";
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

    let content = format!("hosted b15 payload {export_id}").into_bytes();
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

fn carrier_with_pred(
    signer_id: &str,
    key: &SigningKey,
    predecessor: Option<EnvelopeId>,
    payload: Vec<u8>,
) -> Envelope {
    let body = Body {
        domain: HOSTED_IMPORT_DOMAIN.to_string(),
        context: TENANT_A.to_string(),
        subject: None,
        graph: None,
        predecessor,
        signer_id: signer_id.to_string(),
        key: key.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_string(),
        payload_id: PayloadId::of(RAW, &payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    Envelope::sign(body, payload, key).unwrap()
}

fn carrier_envelope(signer_id: &str, key: &SigningKey, payload: Vec<u8>) -> Envelope {
    carrier_with_pred(signer_id, key, None, payload)
}

fn ctx(principal: &str) -> AdmissionContext {
    AdmissionContext::new(principal, TENANT_A, "admission:write").unwrap()
}

fn gate_multi() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", signing_key(21).verifying_key().to_bytes());
    dir.register("bob", signing_key(22).verifying_key().to_bytes());
    dir.register("carol", signing_key(23).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([HOSTED_IMPORT_DOMAIN.to_string()]),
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

struct ToggleOutbox {
    id: HookId,
    fail: Arc<AtomicBool>,
    delivered: Arc<AtomicUsize>,
}
impl OutboxHook for ToggleOutbox {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn deliver(&self, _event: &OutboxEvent) -> Result<(), String> {
        if self.fail.load(Ordering::SeqCst) {
            Err("transient-err".to_string())
        } else {
            self.delivered.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    }
}

#[test]
fn hosted_import_durable_multi_op_survives_restart() {
    let dir = tempfile::tempdir().unwrap();
    let alice = signing_key(21);
    let envs: Vec<Envelope> = (0u64..6)
        .map(|i| {
            carrier_envelope(
                "alice",
                &alice,
                serde_json::to_vec(&sample_export(21, &format!("exp-mop-{i}"))).unwrap(),
            )
        })
        .collect();
    let commits = AtomicUsize::new(0);

    {
        let admission =
            HostedImportAdmission::durable(dir.path(), gate_multi(), Arc::new(AllowReauth));
        for (i, env) in envs.iter().take(4).enumerate() {
            let out = admission
                .admit_import(
                    OperationId::new(format!("hi-mop-{i}")).unwrap(),
                    env,
                    false,
                    &ctx("alice"),
                    |_e, ver| {
                        commits.fetch_add(1, Ordering::SeqCst);
                        Ok(ver.object_count())
                    },
                )
                .unwrap();
            assert!(matches!(
                out,
                HostedImportAdmissionOutcome::Committed { result: 1, .. }
            ));
        }
    }
    assert_eq!(commits.load(Ordering::SeqCst), 4);

    {
        let restarted =
            HostedImportAdmission::durable(dir.path(), gate_multi(), Arc::new(AllowReauth));
        for (i, env) in envs.iter().take(4).enumerate() {
            let out = restarted
                .admit_import(
                    OperationId::new(format!("hi-mop-{i}")).unwrap(),
                    env,
                    false,
                    &ctx("alice"),
                    |_e, _v| {
                        commits.fetch_add(1, Ordering::SeqCst);
                        Ok(0usize)
                    },
                )
                .unwrap();
            assert!(matches!(
                out,
                HostedImportAdmissionOutcome::AlreadyCommitted { .. }
            ));
        }
        for (i, env) in envs.iter().enumerate().skip(4) {
            let out = restarted
                .admit_import(
                    OperationId::new(format!("hi-mop-{i}")).unwrap(),
                    env,
                    false,
                    &ctx("alice"),
                    |_e, ver| {
                        commits.fetch_add(1, Ordering::SeqCst);
                        Ok(ver.object_count())
                    },
                )
                .unwrap();
            assert!(matches!(
                out,
                HostedImportAdmissionOutcome::Committed { result: 1, .. }
            ));
        }
        let err = restarted
            .admit_import(
                OperationId::new("hi-mop-0").unwrap(),
                &envs[5],
                false,
                &ctx("alice"),
                |_e, _v| Ok(0usize),
            )
            .unwrap_err();
        assert_eq!(err.class(), "replay");
    }
    assert_eq!(commits.load(Ordering::SeqCst), 6);
}

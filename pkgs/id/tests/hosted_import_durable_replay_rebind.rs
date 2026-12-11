//! Durable cross-restart replay and rebind oracle for HostedImportAdmission
//! (P-ING-05, issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use ed25519_dalek::SigningKey;
use id::admission::{OperationId, Reauthorizer};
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
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use p2panda_core::SigningKey as ChainSigningKey;

const RAW: HashProfile = HashProfile::RawBlake3_256;
const TENANT_A: &str = "tenant-a";
const SUB: &str = "google-subject-dur";
const CREATED: &str = "2026-12-06T00:00:00Z";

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

    let content = format!("hosted export payload for {export_id}").into_bytes();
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

fn carrier_envelope(signer_id: &str, key: &SigningKey, payload: Vec<u8>) -> Envelope {
    let body = Body {
        domain: HOSTED_IMPORT_DOMAIN.to_string(),
        context: TENANT_A.to_string(),
        subject: None,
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

fn ctx(principal: &str) -> AdmissionContext {
    AdmissionContext::new(principal, TENANT_A, "admission:write").unwrap()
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

struct AllowReauth;

impl Reauthorizer for AllowReauth {
    fn policy_epoch(&self) -> u64 {
        7
    }
    fn reauthorize(
        &self,
        _receipt: &AdmissionReceipt,
        _context: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        Ok(())
    }
}

#[test]
fn durable_hosted_import_replays_and_refuses_rebind_across_restart() {
    let dir = tempfile::tempdir().unwrap();
    let alice = signing_key(21);
    let env1 = carrier_envelope(
        "alice",
        &alice,
        serde_json::to_vec(&sample_export(21, "exp-dur-1")).unwrap(),
    );
    let env2 = carrier_envelope(
        "alice",
        &alice,
        serde_json::to_vec(&sample_export(21, "exp-dur-2")).unwrap(),
    );
    let op_id = OperationId::new("hosted-dur-op-1").unwrap();
    let commits = AtomicUsize::new(0);

    let first_receipt = {
        let admission = HostedImportAdmission::durable(dir.path(), gate(), Arc::new(AllowReauth));
        let outcome = admission
            .admit_import(op_id.clone(), &env1, false, &ctx("alice"), |_exp, ver| {
                commits.fetch_add(1, Ordering::SeqCst);
                Ok(ver.object_count())
            })
            .unwrap();
        let HostedImportAdmissionOutcome::Committed {
            receipt,
            policy_epoch,
            result,
            ..
        } = outcome
        else {
            panic!("expected Committed on first durable import");
        };
        assert_eq!(policy_epoch, 7);
        assert_eq!(result, 1);
        receipt
    };
    assert_eq!(commits.load(Ordering::SeqCst), 1);

    // Fresh adapter instance after restart replays as AlreadyCommitted and rejects rebind.
    {
        let restarted = HostedImportAdmission::durable(dir.path(), gate(), Arc::new(AllowReauth));
        let replayed = restarted
            .admit_import(op_id.clone(), &env1, false, &ctx("alice"), |_exp, _ver| {
                commits.fetch_add(1, Ordering::SeqCst);
                Ok(0usize)
            })
            .unwrap();
        let HostedImportAdmissionOutcome::AlreadyCommitted { receipt } = replayed else {
            panic!("expected AlreadyCommitted after restart");
        };
        assert_eq!(receipt.envelope_id(), first_receipt.envelope_id());
        assert_eq!(commits.load(Ordering::SeqCst), 1);

        let err = restarted
            .admit_import(op_id, &env2, false, &ctx("alice"), |_exp, _ver| {
                commits.fetch_add(1, Ordering::SeqCst);
                Ok(0usize)
            })
            .unwrap_err();
        assert_eq!(err.stage(), "replay");
        assert_eq!(err.class(), "replay");
        assert_eq!(commits.load(Ordering::SeqCst), 1);
    }
}

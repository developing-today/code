//! Hosted export import ingress through the fixed admission pipeline
//! (P-ING-05, issue #10192).
//!
//! Bypass & model oracle: verifies that `HostedImportAdmission`
//! enforces `carrier gate -> envelope gate -> replay ledger ->
//! prepare hooks -> reauthorize -> commit -> outbox` and that no
//! carrier/gate refusal, unconfirmed unkeyed export, replay conflict,
//! or revoked policy reaches prepare hooks or the commit closure.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, HookId, MemoryOperationLedger, MemoryOutboxJournal, OperationId,
    OperationLedger, OutboxEvent, OutboxHook, PrepareDecision, PrepareHook, PrepareInput,
    Reauthorizer,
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
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use p2panda_core::SigningKey as ChainSigningKey;

const RAW: HashProfile = HashProfile::RawBlake3_256;
const TENANT_A: &str = "tenant-a";
const TENANT_B: &str = "tenant-b";
const SUB: &str = "google-subject-1";
const CREATED: &str = "2026-12-04T00:00:00Z";

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn sample_export(
    user_seed: u8,
    export_id: &str,
    keyed: bool,
) -> (HostedBindingService, HostedExport) {
    let mut svc = HostedBindingService::with_seed("hosted.example", [9u8; 32]);
    let root = signing_key(user_seed);
    svc.signup_account(SUB, None, "free").unwrap();
    let binding = svc
        .complete_browser_ceremony(SUB, &root, Some(false))
        .unwrap();

    let content = b"hosted export blob payload";
    let blob = ExportBlob::new(content.to_vec());
    let doc = DocumentRef::for_bytes("text/plain", content).unwrap();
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

    let signer_opt = if keyed { Some(&root) } else { None };
    let export = build_export(
        &svc,
        &binding,
        Vec::new(),
        vec![object],
        vec![blob],
        signer_opt,
        export_id,
        CREATED,
    );
    (svc, export)
}

fn carrier_envelope(
    domain: &str,
    signer_id: &str,
    key: &SigningKey,
    tenant: &str,
    payload: Vec<u8>,
) -> Envelope {
    let body = Body {
        domain: domain.to_string(),
        context: tenant.to_string(),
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

fn context(principal: &str, tenant: &str) -> AdmissionContext {
    AdmissionContext::new(principal, tenant, "admission:write").unwrap()
}

fn gate() -> AdmissionGate {
    let mut directory = StaticSignerDirectory::new();
    directory.register("alice", signing_key(21).verifying_key().to_bytes());
    directory.register("bob", signing_key(22).verifying_key().to_bytes());
    directory.register("hosted-service", signing_key(9).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([HOSTED_IMPORT_DOMAIN.to_string()]),
        directory,
        ScopeBindingAuthorizer,
    )
}

struct TraceReauthorizer {
    trace: Arc<Mutex<Vec<String>>>,
    revoked: Mutex<bool>,
}

impl Reauthorizer for TraceReauthorizer {
    fn policy_epoch(&self) -> u64 {
        3
    }

    fn reauthorize(
        &self,
        _receipt: &AdmissionReceipt,
        _context: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        self.trace.lock().unwrap().push("reauthorize".to_string());
        if *self.revoked.lock().unwrap() {
            Err(AdmissionRejection::Policy {
                problem: "signer revoked at current policy epoch".to_string(),
            })
        } else {
            Ok(())
        }
    }
}

struct TracePrepareHook {
    id: HookId,
    trace: Arc<Mutex<Vec<String>>>,
}

impl PrepareHook for TracePrepareHook {
    fn id(&self) -> &HookId {
        &self.id
    }

    fn namespace(&self) -> &str {
        "ns/trace"
    }

    fn prepare(&self, _input: &PrepareInput<'_>) -> PrepareDecision {
        self.trace
            .lock()
            .unwrap()
            .push(format!("prepare:{}", self.id.as_str()));
        PrepareDecision::Proceed
    }
}

struct TraceOutboxHook {
    id: HookId,
    trace: Arc<Mutex<Vec<String>>>,
}

impl OutboxHook for TraceOutboxHook {
    fn id(&self) -> &HookId {
        &self.id
    }

    fn deliver(&self, _event: &OutboxEvent) -> Result<(), String> {
        self.trace
            .lock()
            .unwrap()
            .push("outbox:deliver".to_string());
        Ok(())
    }
}

struct Rig {
    admission: HostedImportAdmission,
    reauthorizer: Arc<TraceReauthorizer>,
    ledger: Arc<MemoryOperationLedger>,
    trace: Arc<Mutex<Vec<String>>>,
}

fn rig() -> Rig {
    let trace: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let reauthorizer = Arc::new(TraceReauthorizer {
        trace: trace.clone(),
        revoked: Mutex::new(false),
    });
    let ledger = Arc::new(MemoryOperationLedger::new());
    let mut pipeline = AdmissionPipeline::new(
        gate(),
        reauthorizer.clone(),
        ledger.clone(),
        Arc::new(MemoryOutboxJournal::new()),
    );
    pipeline.register_prepare(Arc::new(TracePrepareHook {
        id: HookId::new("a").unwrap(),
        trace: trace.clone(),
    }));
    pipeline.register_outbox(Arc::new(TraceOutboxHook {
        id: HookId::new("audit").unwrap(),
        trace: trace.clone(),
    }));
    Rig {
        admission: HostedImportAdmission::new(pipeline),
        reauthorizer,
        ledger,
        trace,
    }
}

fn op(id: &str) -> OperationId {
    OperationId::new(id).unwrap()
}

/// Every carrier and gate refusal class fails at stage `gate` before
/// any prepare hook runs, leaves no ledger entry, and never invokes
/// the commit closure.
#[test]
fn gate_refusals_never_reach_hooks_or_commit() {
    let alice = signing_key(21);
    let bob = signing_key(22);
    let mallory = signing_key(33);
    let service_key = signing_key(9);

    let (_svc, export1) = sample_export(21, "export-1", true);
    let (_svc2, export2) = sample_export(21, "export-2", true);
    let (_svc_m, mallory_export) = sample_export(33, "export-m", true);
    let (_svc_u, unkeyed_export) = sample_export(21, "export-u", false);

    let bytes1 = serde_json::to_vec(&export1).unwrap();
    let bytes2 = serde_json::to_vec(&export2).unwrap();
    let mallory_bytes = serde_json::to_vec(&mallory_export).unwrap();
    let unkeyed_bytes = serde_json::to_vec(&unkeyed_export).unwrap();

    let mut forged_outer = carrier_envelope(
        HOSTED_IMPORT_DOMAIN,
        "alice",
        &alice,
        TENANT_A,
        bytes1.clone(),
    );
    forged_outer.signature[0] ^= 0xff;

    // Swapping payload to a second valid export by the same author
    // passes the carrier check and is caught by the outer gate's
    // payload digest check (`class() == "payload"`).
    let mut tampered_payload = carrier_envelope(
        HOSTED_IMPORT_DOMAIN,
        "alice",
        &alice,
        TENANT_A,
        bytes1.clone(),
    );
    tampered_payload.payload = bytes2;

    let unknown_signer = carrier_envelope(
        HOSTED_IMPORT_DOMAIN,
        "mallory",
        &mallory,
        TENANT_A,
        mallory_bytes,
    );
    let wrong_tenant = carrier_envelope(
        HOSTED_IMPORT_DOMAIN,
        "alice",
        &alice,
        TENANT_B,
        bytes1.clone(),
    );
    let wrong_domain = carrier_envelope("id/other", "alice", &alice, TENANT_A, bytes1.clone());
    let undecodable = carrier_envelope(
        HOSTED_IMPORT_DOMAIN,
        "alice",
        &alice,
        TENANT_A,
        b"not-json".to_vec(),
    );
    let authority_mismatch = carrier_envelope(HOSTED_IMPORT_DOMAIN, "bob", &bob, TENANT_A, bytes1);

    let mut bad_manifest_sig_export = export1;
    bad_manifest_sig_export.manifest.signature = "00".repeat(64);
    let bad_manifest_sig = carrier_envelope(
        HOSTED_IMPORT_DOMAIN,
        "alice",
        &alice,
        TENANT_A,
        serde_json::to_vec(&bad_manifest_sig_export).unwrap(),
    );

    let unconfirmed_unkeyed = carrier_envelope(
        HOSTED_IMPORT_DOMAIN,
        "hosted-service",
        &service_key,
        TENANT_A,
        unkeyed_bytes,
    );

    let cases: [(&str, Envelope, &str, &'static str); 9] = [
        (
            "forged outer signature",
            forged_outer,
            "alice",
            "bad_signature",
        ),
        (
            "tampered outer payload",
            tampered_payload,
            "alice",
            "payload",
        ),
        (
            "unknown signer",
            unknown_signer,
            "mallory",
            "signer_binding",
        ),
        ("wrong tenant", wrong_tenant, "alice", "unauthorized"),
        ("wrong carrier domain", wrong_domain, "alice", "malformed"),
        ("undecodable payload", undecodable, "alice", "malformed"),
        (
            "envelope signer does not match export authority",
            authority_mismatch,
            "bob",
            "signer_binding",
        ),
        (
            "invalid manifest signature inside export",
            bad_manifest_sig,
            "alice",
            "bad_signature",
        ),
        (
            "unconfirmed unkeyed export",
            unconfirmed_unkeyed,
            "hosted-service",
            "policy",
        ),
    ];

    for (name, env, principal, expected_class) in cases {
        let rig = rig();
        let commits = AtomicUsize::new(0);
        let err = rig
            .admission
            .admit_import(
                op("op-import-refused"),
                &env,
                false,
                &context(principal, TENANT_A),
                |_export, _verified| {
                    commits.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                },
            )
            .unwrap_err();
        assert_eq!(err.stage(), "gate", "{name}");
        assert_eq!(err.class(), expected_class, "{name}");
        assert!(rig.trace.lock().unwrap().is_empty(), "{name}: no hook ran");
        assert_eq!(
            commits.load(Ordering::SeqCst),
            0,
            "{name}: commit did not run"
        );
        assert!(
            rig.ledger.entry(&op("op-import-refused")).is_none(),
            "{name}: no ledger entry"
        );
    }
}

/// Happy-path import runs the mandatory order, invokes commit once,
/// resolves exact replay as `AlreadyCommitted`, and rejects rebinding
/// the operation ID to a different export.
#[test]
fn happy_path_replay_and_rebind() {
    let rig = rig();
    let alice = signing_key(21);
    let (_svc1, export1) = sample_export(21, "export-1", true);
    let (_svc2, export2) = sample_export(21, "export-2", true);
    let env1 = carrier_envelope(
        HOSTED_IMPORT_DOMAIN,
        "alice",
        &alice,
        TENANT_A,
        serde_json::to_vec(&export1).unwrap(),
    );
    let env2 = carrier_envelope(
        HOSTED_IMPORT_DOMAIN,
        "alice",
        &alice,
        TENANT_A,
        serde_json::to_vec(&export2).unwrap(),
    );

    let commits = AtomicUsize::new(0);
    let outcome = rig
        .admission
        .admit_import(
            op("op-import-1"),
            &env1,
            false,
            &context("alice", TENANT_A),
            |_export, verified| {
                commits.fetch_add(1, Ordering::SeqCst);
                Ok(verified.object_count())
            },
        )
        .unwrap();
    let HostedImportAdmissionOutcome::Committed {
        policy_epoch,
        pending_outbox,
        verified,
        result,
        ..
    } = outcome
    else {
        panic!("expected Committed import");
    };
    assert_eq!(policy_epoch, 3);
    assert!(pending_outbox.is_empty());
    assert_eq!(verified.object_count(), 1);
    assert_eq!(result, 1);
    assert_eq!(commits.load(Ordering::SeqCst), 1);
    assert_eq!(
        *rig.trace.lock().unwrap(),
        ["prepare:a", "reauthorize", "outbox:deliver"]
    );

    // Exact replay resolves as AlreadyCommitted without re-running hooks or commit.
    let replayed = rig
        .admission
        .admit_import(
            op("op-import-1"),
            &env1,
            false,
            &context("alice", TENANT_A),
            |_export, _verified| {
                commits.fetch_add(1, Ordering::SeqCst);
                Ok(0u64)
            },
        )
        .unwrap();
    assert!(matches!(
        replayed,
        HostedImportAdmissionOutcome::AlreadyCommitted { .. }
    ));
    assert_eq!(commits.load(Ordering::SeqCst), 1);
    assert_eq!(rig.trace.lock().unwrap().len(), 3);

    // Rebinding the same OperationId to a different export is rejected.
    let err = rig
        .admission
        .admit_import(
            op("op-import-1"),
            &env2,
            false,
            &context("alice", TENANT_A),
            |_export, _verified| Ok(0u64),
        )
        .unwrap_err();
    assert_eq!(err.class(), "replay");
}

/// An `unkeyed_export` signed by the service key commits only when
/// `confirm_untrusted` is explicitly true.
#[test]
fn unkeyed_export_commits_when_service_signed_and_confirmed() {
    let rig = rig();
    let service_key = signing_key(9);
    let (_svc, export) = sample_export(21, "export-unkeyed", false);
    let env = carrier_envelope(
        HOSTED_IMPORT_DOMAIN,
        "hosted-service",
        &service_key,
        TENANT_A,
        serde_json::to_vec(&export).unwrap(),
    );

    let outcome = rig
        .admission
        .admit_import(
            op("op-import-unkeyed"),
            &env,
            true,
            &context("hosted-service", TENANT_A),
            |_export, verified| Ok(verified.unkeyed_export()),
        )
        .unwrap();
    let HostedImportAdmissionOutcome::Committed {
        verified, result, ..
    } = outcome
    else {
        panic!("expected Committed unkeyed import");
    };
    assert!(verified.unkeyed_export());
    assert!(result);
}

/// Revoked policy blocks commit at reauthorization and leaves the
/// commit closure uninvoked; restoring policy lets retry commit.
#[test]
fn revoked_policy_blocks_commit_and_recovers_on_retry() {
    let rig = rig();
    let alice = signing_key(21);
    let (_svc, export) = sample_export(21, "export-rev", true);
    let env = carrier_envelope(
        HOSTED_IMPORT_DOMAIN,
        "alice",
        &alice,
        TENANT_A,
        serde_json::to_vec(&export).unwrap(),
    );

    let commits = AtomicUsize::new(0);
    *rig.reauthorizer.revoked.lock().unwrap() = true;
    let err = rig
        .admission
        .admit_import(
            op("op-import-rev"),
            &env,
            false,
            &context("alice", TENANT_A),
            |_export, _verified| {
                commits.fetch_add(1, Ordering::SeqCst);
                Ok(())
            },
        )
        .unwrap_err();
    assert_eq!(err.stage(), "reauthorize");
    assert_eq!(err.class(), "policy");
    assert_eq!(commits.load(Ordering::SeqCst), 0);

    *rig.reauthorizer.revoked.lock().unwrap() = false;
    let outcome = rig
        .admission
        .admit_import(
            op("op-import-rev"),
            &env,
            false,
            &context("alice", TENANT_A),
            |_export, _verified| {
                commits.fetch_add(1, Ordering::SeqCst);
                Ok(())
            },
        )
        .unwrap();
    assert!(matches!(
        outcome,
        HostedImportAdmissionOutcome::Committed { .. }
    ));
    assert_eq!(commits.load(Ordering::SeqCst), 1);
}

//! Meta-protocol request ingress through the fixed admission pipeline
//! (P-ING-03, issue #10192).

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
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use id_sync::protocol::{
    META_PROTOCOL_DOMAIN, MetaProtocolAdmission, MetaProtocolAdmissionOutcome, MetaRequest,
};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const TENANT_A: &str = "tenant-a";
const TENANT_B: &str = "tenant-b";

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn carrier(domain: &str, signer: &str, k: &SigningKey, tenant: &str, payload: Vec<u8>) -> Envelope {
    let body = Body {
        domain: domain.to_string(),
        context: tenant.to_string(),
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

fn ctx(principal: &str, tenant: &str) -> AdmissionContext {
    AdmissionContext::new(principal, tenant, "admission:write").unwrap()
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

struct TraceReauth {
    trace: Arc<Mutex<Vec<String>>>,
    revoked: Mutex<bool>,
}

impl Reauthorizer for TraceReauth {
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
                problem: "revoked".to_string(),
            })
        } else {
            Ok(())
        }
    }
}

struct TracePrepare {
    id: HookId,
    trace: Arc<Mutex<Vec<String>>>,
}

impl PrepareHook for TracePrepare {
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

struct TraceOutbox {
    id: HookId,
    trace: Arc<Mutex<Vec<String>>>,
}

impl OutboxHook for TraceOutbox {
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
    admission: MetaProtocolAdmission,
    reauth: Arc<TraceReauth>,
    ledger: Arc<MemoryOperationLedger>,
    trace: Arc<Mutex<Vec<String>>>,
}

fn rig() -> Rig {
    let trace = Arc::new(Mutex::new(Vec::new()));
    let reauth = Arc::new(TraceReauth {
        trace: trace.clone(),
        revoked: Mutex::new(false),
    });
    let ledger = Arc::new(MemoryOperationLedger::new());
    let mut pipeline = AdmissionPipeline::new(
        gate(),
        reauth.clone(),
        ledger.clone(),
        Arc::new(MemoryOutboxJournal::new()),
    );
    pipeline.register_prepare(Arc::new(TracePrepare {
        id: HookId::new("a").unwrap(),
        trace: trace.clone(),
    }));
    pipeline.register_outbox(Arc::new(TraceOutbox {
        id: HookId::new("audit").unwrap(),
        trace: trace.clone(),
    }));
    Rig {
        admission: MetaProtocolAdmission::new(pipeline),
        reauth,
        ledger,
        trace,
    }
}

fn op(id: &str) -> OperationId {
    OperationId::new(id).unwrap()
}

#[test]
fn gate_refusals_and_reserved_archive_tags_never_reach_commit() {
    let alice = key(11);
    let mallory = key(33);
    let list_bytes = postcard::to_allocvec(&MetaRequest::List).unwrap();
    let get_bytes = postcard::to_allocvec(&MetaRequest::Get {
        filename: "readme.md".to_string(),
    })
    .unwrap();
    let reserved_set = postcard::to_allocvec(&MetaRequest::SetTag {
        subject: b"file".to_vec(),
        key: b"archive.replace".to_vec(),
        value: Some(b"other".to_vec()),
    })
    .unwrap();
    let reserved_del = postcard::to_allocvec(&MetaRequest::DelTag {
        subject: b"file".to_vec(),
        key: b"archive.owner".to_vec(),
        value: None,
    })
    .unwrap();

    let mut forged = carrier(
        META_PROTOCOL_DOMAIN,
        "alice",
        &alice,
        TENANT_A,
        list_bytes.clone(),
    );
    forged.signature[0] ^= 0xff;
    let mut tampered = carrier(
        META_PROTOCOL_DOMAIN,
        "alice",
        &alice,
        TENANT_A,
        list_bytes.clone(),
    );
    tampered.payload = get_bytes;

    let cases: [(&str, Envelope, &str, &'static str); 8] = [
        ("forged sig", forged, "alice", "bad_signature"),
        ("tampered payload", tampered, "alice", "payload"),
        (
            "unknown signer",
            carrier(
                META_PROTOCOL_DOMAIN,
                "mallory",
                &mallory,
                TENANT_A,
                list_bytes.clone(),
            ),
            "mallory",
            "signer_binding",
        ),
        (
            "wrong tenant",
            carrier(
                META_PROTOCOL_DOMAIN,
                "alice",
                &alice,
                TENANT_B,
                list_bytes.clone(),
            ),
            "alice",
            "unauthorized",
        ),
        (
            "wrong domain",
            carrier("id/other", "alice", &alice, TENANT_A, list_bytes),
            "alice",
            "malformed",
        ),
        (
            "bad postcard",
            carrier(
                META_PROTOCOL_DOMAIN,
                "alice",
                &alice,
                TENANT_A,
                vec![0xff; 6],
            ),
            "alice",
            "malformed",
        ),
        (
            "reserved archive.replace SetTag",
            carrier(
                META_PROTOCOL_DOMAIN,
                "alice",
                &alice,
                TENANT_A,
                reserved_set,
            ),
            "alice",
            "policy",
        ),
        (
            "reserved archive.owner DelTag",
            carrier(
                META_PROTOCOL_DOMAIN,
                "alice",
                &alice,
                TENANT_A,
                reserved_del,
            ),
            "alice",
            "policy",
        ),
    ];

    for (name, env, principal, expected_class) in cases {
        let rig = rig();
        let commits = AtomicUsize::new(0);
        let err = rig
            .admission
            .admit_request(op("op-ref"), &env, &ctx(principal, TENANT_A), |_| {
                commits.fetch_add(1, Ordering::SeqCst);
                Ok(())
            })
            .unwrap_err();
        assert_eq!(err.stage(), "gate", "{name}");
        assert_eq!(err.class(), expected_class, "{name}");
        assert!(rig.trace.lock().unwrap().is_empty(), "{name}");
        assert_eq!(commits.load(Ordering::SeqCst), 0, "{name}");
        assert!(rig.ledger.entry(&op("op-ref")).is_none(), "{name}");
    }
}

#[test]
fn happy_path_replay_rebind_and_revocation() {
    let rig = rig();
    let alice = key(11);
    let env1 = carrier(
        META_PROTOCOL_DOMAIN,
        "alice",
        &alice,
        TENANT_A,
        postcard::to_allocvec(&MetaRequest::List).unwrap(),
    );
    let env2 = carrier(
        META_PROTOCOL_DOMAIN,
        "alice",
        &alice,
        TENANT_A,
        postcard::to_allocvec(&MetaRequest::Get {
            filename: "a.txt".to_string(),
        })
        .unwrap(),
    );

    *rig.reauth.revoked.lock().unwrap() = true;
    let err = rig
        .admission
        .admit_request(op("op-m1"), &env1, &ctx("alice", TENANT_A), |_| Ok(()))
        .unwrap_err();
    assert_eq!(err.stage(), "reauthorize");
    assert_eq!(err.class(), "policy");
    rig.trace.lock().unwrap().clear();

    *rig.reauth.revoked.lock().unwrap() = false;
    let commits = AtomicUsize::new(0);
    let out = rig
        .admission
        .admit_request(op("op-m1"), &env1, &ctx("alice", TENANT_A), |req| {
            commits.fetch_add(1, Ordering::SeqCst);
            Ok(matches!(req, MetaRequest::List))
        })
        .unwrap();
    let MetaProtocolAdmissionOutcome::Committed { result, .. } = out else {
        panic!("expected Committed");
    };
    assert!(result);
    assert_eq!(commits.load(Ordering::SeqCst), 1);
    assert_eq!(
        *rig.trace.lock().unwrap(),
        ["prepare:a", "reauthorize", "outbox:deliver"]
    );

    let replay = rig
        .admission
        .admit_request(op("op-m1"), &env1, &ctx("alice", TENANT_A), |_| {
            commits.fetch_add(1, Ordering::SeqCst);
            Ok(false)
        })
        .unwrap();
    assert!(matches!(
        replay,
        MetaProtocolAdmissionOutcome::AlreadyCommitted { .. }
    ));
    assert_eq!(commits.load(Ordering::SeqCst), 1);

    let rebind = rig
        .admission
        .admit_request(op("op-m1"), &env2, &ctx("alice", TENANT_A), |_| Ok(()))
        .unwrap_err();
    assert_eq!(rebind.class(), "replay");
}

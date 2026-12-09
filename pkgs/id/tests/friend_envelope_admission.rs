//! Friend-envelope ingress through the fixed admission pipeline
//! (P-ING-01, issue #10192).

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
use id_core::signed_envelope::{Body, Envelope as SignedEnvelope, PayloadId, SUITE_ED25519};
use id_sync::envelope::{
    Envelope as FriendEnvelope, EnvelopeKind, FRIEND_ENVELOPE_DOMAIN, FriendEnvelopeAdmission,
    FriendEnvelopeAdmissionOutcome,
};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const TENANT_A: &str = "tenant-a";
const TENANT_B: &str = "tenant-b";

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn hex_pub(k: &SigningKey) -> String {
    k.verifying_key()
        .to_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn signed_friend(from_key: &SigningKey, to_key: &SigningKey, at: u64) -> FriendEnvelope {
    FriendEnvelope::signed(
        from_key,
        EnvelopeKind::FriendRequest,
        &hex_pub(from_key),
        &hex_pub(to_key),
        "world-home",
        None,
        at,
    )
    .unwrap()
}

fn carrier(
    domain: &str,
    signer_id: &str,
    signer_key: &SigningKey,
    tenant: &str,
    payload: Vec<u8>,
) -> SignedEnvelope {
    let body = Body {
        domain: domain.to_string(),
        context: tenant.to_string(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: signer_id.to_string(),
        key: signer_key.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_string(),
        payload_id: PayloadId::of(RAW, &payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    SignedEnvelope::sign(body, payload, signer_key).unwrap()
}

fn ctx(principal: &str, tenant: &str) -> AdmissionContext {
    AdmissionContext::new(principal, tenant, "admission:write").unwrap()
}

fn gate() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    dir.register("bob", key(22).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([FRIEND_ENVELOPE_DOMAIN.to_string()]),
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
    admission: FriendEnvelopeAdmission,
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
        admission: FriendEnvelopeAdmission::new(pipeline),
        reauth,
        ledger,
        trace,
    }
}

fn op(id: &str) -> OperationId {
    OperationId::new(id).unwrap()
}

#[test]
fn gate_refusals_never_reach_hooks_or_commit() {
    let alice = key(11);
    let bob = key(22);
    let mallory = key(33);

    let f1 = signed_friend(&alice, &bob, 100);
    let f2 = signed_friend(&alice, &bob, 200);
    let fm = signed_friend(&mallory, &bob, 100);

    let b1 = serde_json::to_vec(&f1).unwrap();
    let b2 = serde_json::to_vec(&f2).unwrap();
    let bm = serde_json::to_vec(&fm).unwrap();

    let mut forged_outer = carrier(
        FRIEND_ENVELOPE_DOMAIN,
        "alice",
        &alice,
        TENANT_A,
        b1.clone(),
    );
    forged_outer.signature[0] ^= 0xff;

    let mut tampered = carrier(
        FRIEND_ENVELOPE_DOMAIN,
        "alice",
        &alice,
        TENANT_A,
        b1.clone(),
    );
    tampered.payload = b2;

    let unknown = carrier(FRIEND_ENVELOPE_DOMAIN, "mallory", &mallory, TENANT_A, bm);
    let wrong_tenant = carrier(
        FRIEND_ENVELOPE_DOMAIN,
        "alice",
        &alice,
        TENANT_B,
        b1.clone(),
    );
    let wrong_domain = carrier("id/other", "alice", &alice, TENANT_A, b1.clone());
    let bad_json = carrier(
        FRIEND_ENVELOPE_DOMAIN,
        "alice",
        &alice,
        TENANT_A,
        b"bad".to_vec(),
    );
    let sender_mismatch = carrier(FRIEND_ENVELOPE_DOMAIN, "bob", &bob, TENANT_A, b1);

    let mut bad_inner = f1;
    bad_inner.signature = "00".repeat(64);
    let bad_inner_env = carrier(
        FRIEND_ENVELOPE_DOMAIN,
        "alice",
        &alice,
        TENANT_A,
        serde_json::to_vec(&bad_inner).unwrap(),
    );

    let cases: [(&str, SignedEnvelope, &str, &'static str); 8] = [
        ("forged outer sig", forged_outer, "alice", "bad_signature"),
        ("tampered outer payload", tampered, "alice", "payload"),
        ("unknown signer", unknown, "mallory", "signer_binding"),
        ("wrong tenant", wrong_tenant, "alice", "unauthorized"),
        ("wrong domain", wrong_domain, "alice", "malformed"),
        ("bad json", bad_json, "alice", "malformed"),
        ("sender mismatch", sender_mismatch, "bob", "signer_binding"),
        (
            "bad inner friend sig",
            bad_inner_env,
            "alice",
            "bad_signature",
        ),
    ];

    for (name, env, principal, expected_class) in cases {
        let rig = rig();
        let commits = AtomicUsize::new(0);
        let err = rig
            .admission
            .admit(op("op-ref"), &env, &ctx(principal, TENANT_A), |_| {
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
    let bob = key(22);
    let f1 = signed_friend(&alice, &bob, 100);
    let f2 = signed_friend(&alice, &bob, 200);
    let env1 = carrier(
        FRIEND_ENVELOPE_DOMAIN,
        "alice",
        &alice,
        TENANT_A,
        serde_json::to_vec(&f1).unwrap(),
    );
    let env2 = carrier(
        FRIEND_ENVELOPE_DOMAIN,
        "alice",
        &alice,
        TENANT_A,
        serde_json::to_vec(&f2).unwrap(),
    );

    // Revoked blocks commit
    *rig.reauth.revoked.lock().unwrap() = true;
    let err = rig
        .admission
        .admit(op("op-1"), &env1, &ctx("alice", TENANT_A), |_| Ok(()))
        .unwrap_err();
    assert_eq!(err.stage(), "reauthorize");
    assert_eq!(err.class(), "policy");
    rig.trace.lock().unwrap().clear();

    // Restored commits in mandatory order
    *rig.reauth.revoked.lock().unwrap() = false;
    let commits = AtomicUsize::new(0);
    let out = rig
        .admission
        .admit(op("op-1"), &env1, &ctx("alice", TENANT_A), |e| {
            commits.fetch_add(1, Ordering::SeqCst);
            Ok(e.id.clone())
        })
        .unwrap();
    let FriendEnvelopeAdmissionOutcome::Committed { result, .. } = out else {
        panic!("expected Committed");
    };
    assert_eq!(result, f1.id);
    assert_eq!(commits.load(Ordering::SeqCst), 1);
    assert_eq!(
        *rig.trace.lock().unwrap(),
        ["prepare:a", "reauthorize", "outbox:deliver"]
    );

    // Exact replay -> AlreadyCommitted
    let replay = rig
        .admission
        .admit(op("op-1"), &env1, &ctx("alice", TENANT_A), |_| {
            commits.fetch_add(1, Ordering::SeqCst);
            Ok(String::new())
        })
        .unwrap();
    assert!(matches!(
        replay,
        FriendEnvelopeAdmissionOutcome::AlreadyCommitted { .. }
    ));
    assert_eq!(commits.load(Ordering::SeqCst), 1);

    // Rebind -> replay rejection
    let rebind = rig
        .admission
        .admit(op("op-1"), &env2, &ctx("alice", TENANT_A), |_| Ok(()))
        .unwrap_err();
    assert_eq!(rebind.class(), "replay");
}

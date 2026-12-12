//! 3-tenant isolation matrix oracle for FriendEnvelopeAdmission
//! (P-ING-01, issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, HookId, MemoryOperationLedger, MemoryOutboxJournal, OperationId,
    PrepareDecision, PrepareHook, PrepareInput, Reauthorizer,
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
const TENANTS: [&str; 3] = ["tenant-a", "tenant-b", "tenant-c"];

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
    signer_id: &str,
    signer_key: &SigningKey,
    tenant: &str,
    payload: Vec<u8>,
) -> SignedEnvelope {
    let body = Body {
        domain: FRIEND_ENVELOPE_DOMAIN.to_string(),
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

fn gate() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([FRIEND_ENVELOPE_DOMAIN.to_string()]),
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

struct CountingPrepare {
    id: HookId,
    calls: Arc<AtomicUsize>,
}

impl PrepareHook for CountingPrepare {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn namespace(&self) -> &str {
        "ns/tenant-probe"
    }
    fn prepare(&self, _input: &PrepareInput<'_>) -> PrepareDecision {
        self.calls.fetch_add(1, Ordering::SeqCst);
        PrepareDecision::Proceed
    }
}

#[test]
fn three_tenant_matrix_admits_matching_and_refuses_all_cross_tenant_pairs() {
    let alice = key(11);
    let bob = key(22);
    let payload = serde_json::to_vec(&signed_friend(&alice, &bob, 600)).unwrap();

    let mut admitted = 0usize;
    let mut refused = 0usize;
    for (ei, env_tenant) in TENANTS.iter().enumerate() {
        let env = carrier("alice", &alice, env_tenant, payload.clone());
        for (ci, ctx_tenant) in TENANTS.iter().enumerate() {
            let prep_calls = Arc::new(AtomicUsize::new(0));
            let mut pipeline = AdmissionPipeline::new(
                gate(),
                Arc::new(AllowReauth),
                Arc::new(MemoryOperationLedger::new()),
                Arc::new(MemoryOutboxJournal::new()),
            );
            pipeline.register_prepare(Arc::new(CountingPrepare {
                id: HookId::new("tp").unwrap(),
                calls: prep_calls.clone(),
            }));
            let admission = FriendEnvelopeAdmission::new(pipeline);
            let ctx = AdmissionContext::new("alice", *ctx_tenant, "admission:write").unwrap();
            let op_id = OperationId::new(format!("friend-mt-{ei}-{ci}")).unwrap();
            let commits = AtomicUsize::new(0);

            let res = admission.admit(op_id, &env, &ctx, |_| {
                commits.fetch_add(1, Ordering::SeqCst);
                Ok(())
            });
            if env_tenant == ctx_tenant {
                assert!(matches!(
                    res.unwrap(),
                    FriendEnvelopeAdmissionOutcome::Committed { .. }
                ));
                assert_eq!(prep_calls.load(Ordering::SeqCst), 1);
                assert_eq!(commits.load(Ordering::SeqCst), 1);
                admitted += 1;
            } else {
                let err = res.unwrap_err();
                assert_eq!(err.stage(), "gate");
                assert_eq!(err.class(), "unauthorized");
                assert_eq!(prep_calls.load(Ordering::SeqCst), 0);
                assert_eq!(commits.load(Ordering::SeqCst), 0);
                refused += 1;
            }
        }
    }
    assert_eq!(admitted, 3);
    assert_eq!(refused, 6);
}

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use ed25519_dalek::SigningKey;
use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, GatePolicy, ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use id_store::admission::{
    AdmissionClaims, AdmissionPipeline, MemoryOperationLedger, MemoryOutboxJournal, OperationId,
};

struct AllowReauth;

impl id_store::admission::Reauthorizer for AllowReauth {
    fn policy_epoch(&self) -> u64 {
        1
    }

    fn reauthorize(
        &self,
        _receipt: &id_core::admission_gate::AdmissionReceipt,
        _context: &id_core::admission_gate::AdmissionContext,
    ) -> Result<(), id_core::admission_gate::AdmissionRejection> {
        Ok(())
    }
}

fn unsigned_carrier(domain: &str, payload: &[u8]) -> (SigningKey, Envelope) {
    let key = SigningKey::from_bytes(&[41_u8; 32]);
    let body = Body {
        domain: domain.to_owned(),
        context: "tenant-a".to_owned(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: "alice".to_owned(),
        key: key.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_owned(),
        payload_id: PayloadId::of(HashProfile::RawBlake3_256, payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    let env = Envelope {
        body,
        payload: payload.to_vec(),
        signature: [0_u8; 64],
    };
    (key, env)
}

fn tv_pipeline(key: &SigningKey, max_bytes: Option<u64>) -> (AdmissionContext, AdmissionPipeline) {
    let ctx = AdmissionContext::new("alice", "tenant-a", "admission:write").unwrap();
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key.verifying_key().to_bytes());
    let mut policy = GatePolicy::admitting(["id/bridge".to_owned()]);
    if let Some(limit) = max_bytes {
        policy = policy.with_max_payload_bytes(limit);
    }
    let gate = AdmissionGate::new(policy, dir, ScopeBindingAuthorizer);
    let pipeline = AdmissionPipeline::new(
        gate,
        Arc::new(AllowReauth),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    (ctx, pipeline)
}

fn sample_claims() -> AdmissionClaims {
    AdmissionClaims::bridge(
        "peer-alpha",
        "binding-1",
        "topic.events",
        Some([0x11_u8; 32]),
        vec![[0x22_u8; 32]],
    )
    .unwrap()
}

use id_store::admission::{HookId, PrepareDecision, PrepareHook, PrepareInput};
use std::sync::atomic::{AtomicBool, Ordering};

struct ClaimsCheckHook {
    id: HookId,
    matched: Arc<AtomicBool>,
}

impl PrepareHook for ClaimsCheckHook {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn namespace(&self) -> &str {
        "hook.claims"
    }
    fn prepare(&self, input: &PrepareInput<'_>) -> PrepareDecision {
        if input.claims.peer_id() == "peer-alpha"
            && input.claims.binding_id() == "binding-1"
            && input.claims.topic() == "topic.events"
        {
            self.matched.store(true, Ordering::SeqCst);
        }
        PrepareDecision::Proceed
    }
}

#[test]
fn prepare_hook_receives_verified_bridge_claims() {
    let (key, env) = unsigned_carrier("id/bridge", b"tv-prep");
    let (ctx, mut pipeline) = tv_pipeline(&key, None);
    let matched = Arc::new(AtomicBool::new(false));
    pipeline.register_prepare(Arc::new(ClaimsCheckHook {
        id: HookId::new("hook-claims-1").unwrap(),
        matched: Arc::clone(&matched),
    }));

    pipeline
        .run_transport_verified(
            OperationId::new("op-tv-prep-1").unwrap(),
            &env,
            &ctx,
            sample_claims(),
            |_, _, _| Ok(()),
            |_| Ok(()),
        )
        .unwrap();
    assert!(matched.load(Ordering::SeqCst));
}

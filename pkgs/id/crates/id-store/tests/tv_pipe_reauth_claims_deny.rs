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
    let gate = AdmissionGate::new(policy, Arc::new(dir), Arc::new(ScopeBindingAuthorizer));
    let pipeline = AdmissionPipeline::new(
        gate,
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

use id_core::admission_gate::AdmissionRejection;
use id_store::admission::LifecycleRejection;

#[test]
fn reauthorize_claims_denial_blocks_commit_at_reauthorize_stage() {
    let (key, env) = unsigned_carrier("id/bridge", b"tv-reauth-deny");
    let (ctx, pipeline) = tv_pipeline(&key, None);
    let mut committed = false;

    let err = pipeline
        .run_transport_verified(
            OperationId::new("op-tv-deny-1").unwrap(),
            &env,
            &ctx,
            sample_claims(),
            |_, _, _| {
                Err(AdmissionRejection::Unauthorized {
                    reason: "bridge lease revoked".to_owned(),
                })
            },
            |_| {
                committed = true;
                Ok(())
            },
        )
        .unwrap_err();
    assert_eq!(err.stage(), "reauthorize");
    assert_eq!(err.class(), "unauthorized");
    assert!(matches!(err, LifecycleRejection::Reauthorization(_)));
    assert!(!committed);
}

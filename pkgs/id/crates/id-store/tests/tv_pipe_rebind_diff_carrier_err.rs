#![allow(clippy::unwrap_used, clippy::expect_used)]
//! # ABI.md Drift Audit (`2027-01-01T00:08:21Z`)
//!
//! Audited against `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`, and
//! `pkgs/id/examples/roc-stdio/platform.roc` at base `2bb4e15ef853981ddfc531e4b8d416ebac8feed6`.
//!
//! - **Surface**: Pure Rust `id-store` integration test verifying TV pipe rebind admission errors
//!   across differing carriers; defines no `extern "C"`, `#[no_mangle]`, `roc_fx_*`, or
//!   `roc_alloc` FFI symbols.
//! - **Drift Status**: Zero ABI drift detected; no Roc host/guest ABI surface is touched.

use std::sync::Arc;

use ed25519_dalek::SigningKey;
use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use id_store::admission::{
    AdmissionClaims, AdmissionPipeline, MemoryOperationLedger, MemoryOutboxJournal, OperationId,
    Reauthorizer,
};

struct AlwaysAllow;
impl Reauthorizer for AlwaysAllow {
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
        Arc::new(AlwaysAllow),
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

use id_store::admission::LifecycleRejection;

#[test]
fn transport_verified_rebind_different_carrier_returns_replay_error() {
    let (key, env1) = unsigned_carrier("id/bridge", b"carrier-1");
    let (_k2, env2) = unsigned_carrier("id/bridge", b"carrier-2");
    let (ctx, pipeline) = tv_pipeline(&key, None);
    let op = OperationId::new("op-tv-rebind-1").unwrap();

    pipeline
        .run_transport_verified(
            op.clone(),
            &env1,
            &ctx,
            sample_claims(),
            |_, _, _| Ok(()),
            |_| Ok(()),
        )
        .unwrap();

    let err = pipeline
        .run_transport_verified(
            op,
            &env2,
            &ctx,
            sample_claims(),
            |_, _, _| Ok(()),
            |_| Ok(()),
        )
        .unwrap_err();
    assert_eq!(err.stage(), "replay");
    assert_eq!(err.class(), "replay");
    assert!(matches!(err, LifecycleRejection::Replay { .. }));
}

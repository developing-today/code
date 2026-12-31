//! Residency oracle: unapproved evidence source refusal.
//!
//! Refs #10192
//!
//! ABI drift-audit scope (Run 223, 2026-12-31T12:06:40Z):
//! Pure Rust residency oracle test suite covering untrusted evidence source denial
//! in `id_core::residency`; defines no `extern "C"` FFI exports, host shims, or Roc
//! platform bindings. Audited against `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-world/platform.roc`, `pkgs/id/examples/roc-web-wasm/ABI.md`,
//! `pkgs/id/examples/roc-web-wasm/platform.roc`, and `pkgs/id/examples/roc-stdio/platform.roc`:
//! zero ABI drift observed.

use id_core::residency::{
    Decision, DenyReason, Evidence, EvidenceVerifier, Hop, Jurisdiction, Plane, Policy, ResourceId,
    Scope, evaluate,
};

struct FixedVerifier {
    sig_ok: bool,
    is_revoked: bool,
}

impl EvidenceVerifier for FixedVerifier {
    fn signature_valid(&self, _evidence: &Evidence) -> bool {
        self.sig_ok
    }

    fn revoked(&self, _evidence: &Evidence) -> bool {
        self.is_revoked
    }
}

fn single_plane_policy(plane: Plane) -> Policy {
    let mut p = Policy::new(["root-eu".to_owned()])
        .allow(plane, &["eu"], &["res-eu-1"])
        .trust_evidence_source(plane, "provider-api");
    p.required.clear();
    p.required.insert(plane);
    p
}

fn valid_evidence(plane: Plane) -> Evidence {
    Evidence {
        issuer: "root-eu".to_owned(),
        resource: ResourceId("res-eu-1".to_owned()),
        plane,
        jurisdiction: Jurisdiction("eu".to_owned()),
        source: "provider-api".to_owned(),
        expires_at: 2_000,
        serial: "ser-1".to_owned(),
        signature: vec![1, 2, 3],
    }
}

#[test]
fn unapproved_evidence_source_returns_out_of_policy() {
    let policy = single_plane_policy(Plane::Storage);
    let verifier = FixedVerifier {
        sig_ok: true,
        is_revoked: false,
    };
    let mut ev = valid_evidence(Plane::Storage);
    ev.source = "self-declared".to_owned();
    let hop = Hop {
        plane: Plane::Storage,
        resource: ResourceId("res-eu-1".to_owned()),
        evidence: Some(&ev),
    };
    let decision = evaluate(&Scope::Scoped(policy), &[hop], 1_000, &verifier);
    assert_eq!(
        decision,
        Decision::Deny(vec![DenyReason::OutOfPolicy(Plane::Storage)])
    );
}

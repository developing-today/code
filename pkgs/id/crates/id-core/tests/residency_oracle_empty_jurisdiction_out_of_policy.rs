//! Residency oracle: empty jurisdiction label is never valid.
//!
//! Refs #10192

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
fn empty_jurisdiction_denies_even_if_listed_in_policy() {
    let mut policy = Policy::new(["root-eu".to_owned()])
        .allow(Plane::Storage, &[""], &["res-eu-1"])
        .trust_evidence_source(Plane::Storage, "provider-api");
    policy.required.clear();
    policy.required.insert(Plane::Storage);
    let verifier = FixedVerifier {
        sig_ok: true,
        is_revoked: false,
    };
    let mut ev = valid_evidence(Plane::Storage);
    ev.jurisdiction = Jurisdiction(String::new());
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

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_core::residency::{
    Decision, DenyReason, Evidence, EvidenceVerifier, Hop, Jurisdiction, Plane, Policy, ResourceId,
    Scope, evaluate,
};

struct StaticVerifier {
    valid: bool,
    revoked: bool,
}

impl EvidenceVerifier for StaticVerifier {
    fn signature_valid(&self, _evidence: &Evidence) -> bool {
        self.valid
    }

    fn revoked(&self, _evidence: &Evidence) -> bool {
        self.revoked
    }
}

#[test]
fn residency_evaluate_unscoped_allows_without_evidence() {
    let hop = Hop {
        plane: Plane::Storage,
        resource: ResourceId("store-1".to_owned()),
        evidence: None,
    };
    let verifier = StaticVerifier {
        valid: true,
        revoked: false,
    };
    assert_eq!(
        evaluate(&Scope::Unscoped, &[hop], 100, &verifier),
        Decision::Allow
    );
    assert_eq!(Plane::ALL.len(), 4);
}

#[test]
fn residency_evaluate_scoped_enforces_evidence_and_expiry() {
    // Current contract (residency.rs Policy::new doc): a default policy
    // requires evidence for EVERY plane, so a single-plane scenario must
    // narrow `required` to the plane it exercises — the same pattern
    // production's own residency tests use (`p.required =
    // [Plane::Storage].into()`).
    let mut policy = Policy::new(["ca-1".to_owned()])
        .allow(Plane::Storage, &["EU"], &["store-eu"])
        .trust_evidence_source(Plane::Storage, "attestor-v1");
    policy.required = [Plane::Storage].into();
    let scope = Scope::Scoped(policy);
    let verifier = StaticVerifier {
        valid: true,
        revoked: false,
    };

    let missing_hop = Hop {
        plane: Plane::Storage,
        resource: ResourceId("store-eu".to_owned()),
        evidence: None,
    };
    assert_eq!(
        evaluate(&scope, &[missing_hop], 500, &verifier),
        Decision::Deny(vec![DenyReason::NoEvidence(Plane::Storage)])
    );

    let evidence = Evidence {
        issuer: "ca-1".to_owned(),
        resource: ResourceId("store-eu".to_owned()),
        plane: Plane::Storage,
        jurisdiction: Jurisdiction("EU".to_owned()),
        source: "attestor-v1".to_owned(),
        expires_at: 1_000,
        serial: "ser-1".to_owned(),
        signature: vec![1, 2, 3],
    };
    let valid_hop = Hop {
        plane: Plane::Storage,
        resource: ResourceId("store-eu".to_owned()),
        evidence: Some(&evidence),
    };
    assert_eq!(
        evaluate(&scope, &[valid_hop.clone()], 500, &verifier),
        Decision::Allow
    );
    assert_eq!(
        evaluate(&scope, &[valid_hop], 1_001, &verifier),
        Decision::Deny(vec![DenyReason::Expired(Plane::Storage)])
    );
}

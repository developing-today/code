//! Residency oracle: full 4-plane valid path allows.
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
fn all_four_required_planes_with_valid_evidence_allow() {
    let mut policy = Policy::new(["root-eu".to_owned()]);
    for plane in Plane::ALL {
        policy = policy
            .allow(plane, &["eu"], &["res-eu-1"])
            .trust_evidence_source(plane, "provider-api");
    }
    let verifier = FixedVerifier {
        sig_ok: true,
        is_revoked: false,
    };
    let evs: Vec<Evidence> = Plane::ALL.into_iter().map(valid_evidence).collect();
    let hops: Vec<Hop<'_>> = evs
        .iter()
        .map(|ev| Hop {
            plane: ev.plane,
            resource: ev.resource.clone(),
            evidence: Some(ev),
        })
        .collect();

    let decision = evaluate(&Scope::Scoped(policy), &hops, 1_500, &verifier);
    assert_eq!(decision, Decision::Allow);
    assert!(decision.is_allow());
}

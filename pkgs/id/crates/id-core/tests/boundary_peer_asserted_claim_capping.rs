#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::boundary_surfaces::{is_trusted_peer, peer_asserted_claim};
use id_core::residency::{
    AssuranceLevel, Evidence, Jurisdiction, Plane, PrivacyClass, ResourceId, SubjectEvidence,
};

fn sample_claim(assurance: AssuranceLevel) -> SubjectEvidence {
    SubjectEvidence {
        subject: "alice".into(),
        assurance,
        basis: "peer-attestation".into(),
        privacy_class: PrivacyClass::VerdictOnly,
        placement_evidence: Evidence {
            issuer: "peer-a".into(),
            resource: ResourceId("r1".into()),
            plane: Plane::Transport,
            jurisdiction: Jurisdiction("eu".into()),
            source: "federation".into(),
            expires_at: 1_000,
            serial: "s1".into(),
            signature: vec![1, 2, 3],
        },
    }
}

#[test]
fn untrusted_peer_claim_is_capped_to_self_declared_while_trusted_passes_unchanged() {
    let roots: BTreeSet<String> = std::iter::once("trusted-peer".to_owned()).collect();
    assert!(is_trusted_peer("trusted-peer", &roots));
    assert!(!is_trusted_peer("random-peer", &roots));

    let capped = peer_asserted_claim(
        "random-peer",
        &roots,
        sample_claim(AssuranceLevel::ProviderVerified),
    );
    assert_eq!(capped.assurance, AssuranceLevel::SelfDeclared);

    let kept = peer_asserted_claim(
        "trusted-peer",
        &roots,
        sample_claim(AssuranceLevel::ProviderVerified),
    );
    assert_eq!(kept.assurance, AssuranceLevel::ProviderVerified);
}

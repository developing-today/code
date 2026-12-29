#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::boundary::{
    ActorId, AssuranceLevel as BoundaryAssurance, BoundaryDeclaration, BoundaryDeclarationBody,
    CapabilityKind, EnforcementPoint, EvidenceRequirement, FailureBehaviour, ScopeRef,
    SubjectClass, effective,
};
use id_core::boundary_surfaces::{FrameworkOutcome, check_surface};
use id_core::residency::{
    AssuranceLevel as ResidencyAssurance, Evidence, EvidenceVerifier, Jurisdiction, Plane, Policy,
    PrivacyClass, ResourceId, Scope, SubjectEvidence,
};

struct OkVerifier;
impl EvidenceVerifier for OkVerifier {
    fn signature_valid(&self, _: &Evidence) -> bool {
        true
    }
    fn revoked(&self, _: &Evidence) -> bool {
        false
    }
}

#[test]
fn accepted_sources_restriction_blocks_unlisted_policy_source() {
    let decl = BoundaryDeclaration::new(BoundaryDeclarationBody {
        capability: CapabilityKind::Residency,
        scope: ScopeRef::Server("srv".into()),
        subject_class: SubjectClass::User,
        evidence_req: EvidenceRequirement {
            minimum_assurance: BoundaryAssurance::OrgAttested,
            accepted_sources: std::iter::once("strict-source".to_owned()).collect(),
        },
        enforcement: std::iter::once(EnforcementPoint::RelayTransit).collect(),
        failure: FailureBehaviour::Deny,
        data_ref: None,
        enabled: true,
        version: 4,
        declared_by: ActorId("admin".into()),
        declared_at: 1,
    })
    .unwrap();
    let eff = effective(Some(&decl), None, None).unwrap();

    let pol = Policy::new(["root".to_owned()])
        .allow(Plane::Transport, &["eu"], &["r"])
        .trust_evidence_source(Plane::Transport, "other-source")
        .trust_evidence_source(Plane::Transport, "strict-source");

    let claim_from_other = [SubjectEvidence {
        subject: "alice".into(),
        assurance: ResidencyAssurance::OrgAttested,
        basis: "att".into(),
        privacy_class: PrivacyClass::VerdictOnly,
        placement_evidence: Evidence {
            issuer: "root".into(),
            resource: ResourceId("r".into()),
            plane: Plane::Transport,
            jurisdiction: Jurisdiction("eu".into()),
            source: "other-source".into(),
            expires_at: 100,
            serial: "1".into(),
            signature: vec![],
        },
    }];

    let res = check_surface(
        EnforcementPoint::RelayTransit,
        &eff,
        4,
        &ScopeRef::Server("srv".into()),
        &ActorId("admin".into()),
        "alice",
        &Scope::Scoped(pol),
        &claim_from_other,
        50,
        &OkVerifier,
    );
    assert!(matches!(res.outcome, FrameworkOutcome::Deny { .. }));
    assert!(res.log_entry.is_some());
}

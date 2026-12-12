#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::boundary::{
    ActorId, AssuranceLevel as BoundaryAssurance, BoundaryDeclaration, BoundaryDeclarationBody,
    CapabilityKind, EnforcementPoint, EvidenceRequirement, FailureBehaviour, ScopeRef,
    SubjectClass, effective,
};
use id_core::boundary_surfaces::{FrameworkOutcome, check_surface};
use id_core::residency::{Evidence, EvidenceVerifier, Scope};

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
fn capability_grant_and_unscoped_checks_allow_without_log_entry() {
    let decl = BoundaryDeclaration::new(BoundaryDeclarationBody {
        capability: CapabilityKind::Residency,
        scope: ScopeRef::Server("srv".into()),
        subject_class: SubjectClass::User,
        evidence_req: EvidenceRequirement {
            minimum_assurance: BoundaryAssurance::ProviderVerified,
            accepted_sources: BTreeSet::new(),
        },
        enforcement: [
            EnforcementPoint::CapabilityGrant,
            EnforcementPoint::Login,
        ]
        .into_iter()
        .collect(),
        failure: FailureBehaviour::Deny,
        data_ref: None,
        enabled: true,
        version: 1,
        declared_by: ActorId("admin".into()),
        declared_at: 1,
    })
    .unwrap();
    let eff = effective(Some(&decl), None, None).unwrap();

    let cap_res = check_surface(
        EnforcementPoint::CapabilityGrant,
        &eff,
        1,
        &ScopeRef::Server("srv".into()),
        &ActorId("admin".into()),
        "alice",
        &Scope::Unscoped,
        &[],
        50,
        &OkVerifier,
    );
    assert_eq!(cap_res.outcome, FrameworkOutcome::Allow);
    assert!(cap_res.log_entry.is_none());

    let unscoped_res = check_surface(
        EnforcementPoint::Login,
        &eff,
        1,
        &ScopeRef::Server("srv".into()),
        &ActorId("admin".into()),
        "alice",
        &Scope::Unscoped,
        &[],
        50,
        &OkVerifier,
    );
    assert_eq!(unscoped_res.outcome, FrameworkOutcome::Allow);
    assert!(unscoped_res.log_entry.is_none());
}

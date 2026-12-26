#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::boundary::{
    ActorId, AssuranceLevel as BoundaryAssurance, BoundaryDeclaration, BoundaryDeclarationBody,
    CapabilityKind, EnforcementPoint, EvidenceRequirement, FailureBehaviour, ScopeRef,
    SubjectClass, effective,
};
use id_core::boundary_surfaces::{FrameworkOutcome, check_surface};
use id_core::residency::{Evidence, EvidenceVerifier, Plane, Policy, Scope};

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
fn declaration_covering_account_creation_does_not_activate_login() {
    let decl = BoundaryDeclaration::new(BoundaryDeclarationBody {
        capability: CapabilityKind::Residency,
        scope: ScopeRef::Server("srv".into()),
        subject_class: SubjectClass::User,
        evidence_req: EvidenceRequirement {
            minimum_assurance: BoundaryAssurance::ProviderVerified,
            accepted_sources: BTreeSet::new(),
        },
        enforcement: std::iter::once(EnforcementPoint::AccountCreation).collect(),
        failure: FailureBehaviour::Deny,
        data_ref: None,
        enabled: true,
        version: 1,
        declared_by: ActorId("admin".into()),
        declared_at: 1,
    })
    .unwrap();
    let eff = effective(Some(&decl), None, None).unwrap();

    let mut pol = Policy::new(["root".to_owned()]);
    for pl in Plane::ALL {
        pol = pol.allow(pl, &["eu"], &["r"]);
    }

    // Even with zero claims, uncovered Login allows without a log entry.
    let res = check_surface(
        EnforcementPoint::Login,
        &eff,
        1,
        &ScopeRef::Server("srv".into()),
        &ActorId("admin".into()),
        "alice",
        &Scope::Scoped(pol),
        &[],
        50,
        &OkVerifier,
    );
    assert_eq!(res.outcome, FrameworkOutcome::Allow);
    assert!(res.log_entry.is_none());
}

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::boundary::{
    ActorId, AssuranceLevel as BoundaryAssurance, BoundaryDeclaration, BoundaryDeclarationBody,
    CapabilityKind, EnforcementPoint, EvidenceRequirement, FailureBehaviour, ScopeRef,
    SubjectClass, effective,
};
use id_core::boundary_surfaces::check_surface;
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
fn failure_behaviours_render_matching_framework_outcomes_and_log_names() {
    let cases = [
        (FailureBehaviour::Warn, "warn", true),
        (FailureBehaviour::StepUp, "step_up", false),
        (FailureBehaviour::Quarantine, "quarantine", false),
        (FailureBehaviour::Deny, "deny", false),
    ];

    let mut pol = Policy::new(["root".to_owned()]);
    for pl in Plane::ALL {
        pol = pol.allow(pl, &["eu"], &["r"]);
    }

    for (failure, expected_name, expected_allow) in cases {
        let decl = BoundaryDeclaration::new(BoundaryDeclarationBody {
            capability: CapabilityKind::Residency,
            scope: ScopeRef::Server("srv".into()),
            subject_class: SubjectClass::User,
            evidence_req: EvidenceRequirement {
                minimum_assurance: BoundaryAssurance::OrgAttested,
                accepted_sources: BTreeSet::new(),
            },
            enforcement: std::iter::once(EnforcementPoint::Login).collect(),
            failure,
            data_ref: None,
            enabled: true,
            version: 3,
            declared_by: ActorId("admin".into()),
            declared_at: 1,
        })
        .unwrap();
        let eff = effective(Some(&decl), None, None).unwrap();

        let res = check_surface(
            EnforcementPoint::Login,
            &eff,
            3,
            &ScopeRef::Server("srv".into()),
            &ActorId("admin".into()),
            "alice",
            &Scope::Scoped(pol.clone()),
            &[],
            50,
            &OkVerifier,
        );
        assert_eq!(res.outcome.name(), expected_name);
        assert_eq!(res.outcome.is_allow(), expected_allow);
        let entry = res.log_entry.expect("non-plain-allow must be logged");
        assert_eq!(entry.outcome, expected_name);
        assert_eq!(entry.boundary_version, 3);
    }
}

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::boundary::{
    ActorId, AssuranceLevel as BoundaryAssurance, BoundaryDeclaration, BoundaryDeclarationBody,
    CapabilityKind, EnforcementPoint, EvidenceRequirement, FailureBehaviour, ScopeRef,
    SubjectClass, effective,
};
use id_core::boundary_surfaces::{EvidenceClass, check_surface};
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
fn decision_log_entry_records_deduped_classes_and_never_leaks_raw_values() {
    let decl = BoundaryDeclaration::new(BoundaryDeclarationBody {
        capability: CapabilityKind::Residency,
        scope: ScopeRef::Server("srv".into()),
        subject_class: SubjectClass::User,
        evidence_req: EvidenceRequirement {
            minimum_assurance: BoundaryAssurance::ProviderVerified,
            accepted_sources: BTreeSet::new(),
        },
        enforcement: std::iter::once(EnforcementPoint::BridgeFederation).collect(),
        failure: FailureBehaviour::Deny,
        data_ref: None,
        enabled: true,
        version: 9,
        declared_by: ActorId("admin".into()),
        declared_at: 1,
    })
    .unwrap();
    let eff = effective(Some(&decl), None, None).unwrap();

    let mut pol = Policy::new(["root".to_owned()])
        .allow(Plane::Transport, &["eu-secret-region"], &["secret-res-42"])
        .trust_evidence_source(Plane::Transport, "control-plane");
    pol.required = std::iter::once(Plane::Transport).collect();

    let weak_claim = SubjectEvidence {
        subject: "secret-alice".into(),
        assurance: ResidencyAssurance::SelfDeclared,
        basis: "secret-basis".into(),
        privacy_class: PrivacyClass::VerdictOnly,
        placement_evidence: Evidence {
            issuer: "root".into(),
            resource: ResourceId("secret-res-42".into()),
            plane: Plane::Transport,
            jurisdiction: Jurisdiction("eu-secret-region".into()),
            source: "control-plane".into(),
            expires_at: 100,
            serial: "secret-serial-99".into(),
            signature: vec![],
        },
    };

    let res = check_surface(
        EnforcementPoint::BridgeFederation,
        &eff,
        9,
        &ScopeRef::Server("srv".into()),
        &ActorId("admin".into()),
        "secret-alice",
        &Scope::Scoped(pol),
        &[weak_claim.clone(), weak_claim],
        50,
        &OkVerifier,
    );
    let entry = res.log_entry.expect("below-bar claim must be logged");
    assert_eq!(
        entry.evidence_classes,
        vec![EvidenceClass {
            plane: "transport".to_owned(),
            source: "control-plane".to_owned(),
            assurance: BoundaryAssurance::SelfDeclared,
        }]
    );
    assert_eq!(entry.reasons, vec!["below_assurance_bar".to_owned()]);

    let serialized = serde_json::to_string(&entry).unwrap();
    for secret in [
        "secret-alice",
        "secret-basis",
        "secret-res-42",
        "eu-secret-region",
        "secret-serial-99",
    ] {
        assert!(
            !serialized.contains(secret),
            "leaked {secret}: {serialized}"
        );
    }
}

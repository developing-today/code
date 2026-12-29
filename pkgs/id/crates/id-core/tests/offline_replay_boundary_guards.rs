#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Defensive offline-replay verification guards for `id_core::boundary`.
//!
//! Covers fail-closed `EnabledWithoutEnforcement` rejection, monotone version
//! and scope/capability checks in `ensure_supersedes`, content-addressed ID
//! tamper detection on serde deserialization, and `EvidenceRequirement::accepts`.

use std::collections::BTreeSet;

use id_core::boundary::{
    ActorId, AssuranceLevel, BoundaryDeclaration, BoundaryDeclarationBody, CapabilityKind,
    DeclarationError, EnforcementPoint, EvidenceRequirement, FailureBehaviour, ScopeRef,
    SubjectClass,
};

fn valid_body(version: u64) -> BoundaryDeclarationBody {
    let mut enforcement = BTreeSet::new();
    enforcement.insert(EnforcementPoint::Login);
    let mut accepted_sources = BTreeSet::new();
    accepted_sources.insert("trusted-ca".to_owned());

    BoundaryDeclarationBody {
        capability: CapabilityKind::Residency,
        scope: ScopeRef::Server("srv-1".to_owned()),
        subject_class: SubjectClass::User,
        evidence_req: EvidenceRequirement {
            minimum_assurance: AssuranceLevel::OrgAttested,
            accepted_sources,
        },
        enforcement,
        failure: FailureBehaviour::Deny,
        data_ref: None,
        enabled: true,
        version,
        declared_by: ActorId("admin-1".to_owned()),
        declared_at: 1_700_000_000 + version,
    }
}

#[test]
fn enabled_declaration_without_enforcement_points_fails_closed() {
    let mut body = valid_body(1);
    body.enforcement.clear();

    assert_eq!(
        BoundaryDeclaration::new(body),
        Err(DeclarationError::EnabledWithoutEnforcement)
    );
}

#[test]
fn supersession_requires_strictly_increasing_version_and_same_scope_and_capability() {
    let v1 = BoundaryDeclaration::new(valid_body(1)).expect("v1 valid");
    let v2 = BoundaryDeclaration::new(valid_body(2)).expect("v2 valid");

    assert!(v2.ensure_supersedes(&v1).is_ok());
    assert_eq!(
        v1.ensure_supersedes(&v1),
        Err(DeclarationError::InvalidVersion)
    );
    assert_eq!(
        v1.ensure_supersedes(&v2),
        Err(DeclarationError::InvalidVersion)
    );

    let mut wrong_scope_body = valid_body(2);
    wrong_scope_body.scope = ScopeRef::Server("srv-2".to_owned());
    let wrong_scope = BoundaryDeclaration::new(wrong_scope_body).expect("valid body");
    assert_eq!(
        wrong_scope.ensure_supersedes(&v1),
        Err(DeclarationError::NotASuccessor)
    );

    let mut wrong_cap_body = valid_body(2);
    wrong_cap_body.capability = CapabilityKind::Sanctions;
    let wrong_cap = BoundaryDeclaration::new(wrong_cap_body).expect("valid body");
    assert_eq!(
        wrong_cap.ensure_supersedes(&v1),
        Err(DeclarationError::NotASuccessor)
    );
}

#[test]
fn tampered_body_after_serialization_is_rejected_by_content_addressed_id_check() {
    let decl = BoundaryDeclaration::new(valid_body(1)).expect("valid declaration");
    let json = serde_json::to_string(&decl).expect("serializes");
    let round_tripped: BoundaryDeclaration =
        serde_json::from_str(&json).expect("untampered declaration deserializes");
    assert_eq!(round_tripped, decl);

    // Mutate a field inside the JSON body without updating the content-addressed id.
    let tampered = json.replace("\"deny\"", "\"warn\"");
    assert_ne!(tampered, json);
    let err = serde_json::from_str::<BoundaryDeclaration>(&tampered);
    assert!(err.is_err());
}

#[test]
fn evidence_requirement_enforces_assurance_floor_and_source_allowlist() {
    let body = valid_body(1);
    let req = &body.evidence_req;

    assert!(!req.accepts(AssuranceLevel::SelfDeclared, "trusted-ca"));
    assert!(req.accepts(AssuranceLevel::OrgAttested, "trusted-ca"));
    assert!(req.accepts(AssuranceLevel::ProviderVerified, "trusted-ca"));
    assert!(!req.accepts(AssuranceLevel::ProviderVerified, "untrusted-source"));
}

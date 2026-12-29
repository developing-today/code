//! Spec-derived test table: `boundary` declarations and effective composition (issue #20793).
//!
//! Contract in `pkgs/id/crates/id-core/src/boundary.rs`:
//! - `EvidenceRequirement::accepts(level, source)` requires `level >= minimum_assurance`
//!   and either empty `accepted_sources` or exact membership of `source`.
//! - `FailureBehaviour::severity()` strictly orders `Warn(0) < StepUp(1) < Quarantine(2) < Deny(3)`.
//! - `BoundaryDeclaration::new` validates: enabled declarations must name >= 1 enforcement
//!   point (`EnabledWithoutEnforcement`); `version >= 1` (`InvalidVersion`); `scope.id()`,
//!   `declared_by`, and any `data_ref.id` must be non-blank (`EmptyIdentity`).
//! - `ensure_supersedes` requires identical `scope` and `capability` (`NotASuccessor`)
//!   and strictly increasing `version` (`InvalidVersion`).
//! - `effective(server, world, user)` ignores disabled declarations, intersects enforcement
//!   points and non-empty accepted sources, takes max failure severity and max assurance
//!   level, and returns `EffectiveConflict` on capability mismatch or empty intersection.
//!
//! Coverage statement: covers evidence acceptance, failure severity ordering, declaration
//! validation and succession rules, and effective boundary narrowing/conflict tables.

use std::collections::BTreeSet;

use id_core::boundary::{
    ActorId, AssuranceLevel, BoundaryDeclaration, BoundaryDeclarationBody, CapabilityKind,
    DeclarationError, EffectiveBoundary, EffectiveConflict, EnforcementPoint, EvidenceRequirement,
    FailureBehaviour, ListVersionRef, ScopeRef, SubjectClass, effective,
};

fn str_set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

fn sample_body(
    capability: CapabilityKind,
    scope: ScopeRef,
    enforcement: &[EnforcementPoint],
    failure: FailureBehaviour,
    minimum_assurance: AssuranceLevel,
    sources: &[&str],
    enabled: bool,
    version: u64,
) -> BoundaryDeclarationBody {
    BoundaryDeclarationBody {
        capability,
        scope,
        subject_class: SubjectClass::User,
        evidence_req: EvidenceRequirement {
            minimum_assurance,
            accepted_sources: str_set(sources),
        },
        enforcement: enforcement.iter().copied().collect(),
        failure,
        data_ref: None,
        enabled,
        version,
        declared_by: ActorId("operator-1".to_owned()),
        declared_at: 1_760_000_000,
    }
}

#[test]
fn spec_table_evidence_requirement_and_failure_severity() {
    let severities: [(FailureBehaviour, u8); 4] = [
        (FailureBehaviour::Warn, 0),
        (FailureBehaviour::StepUp, 1),
        (FailureBehaviour::Quarantine, 2),
        (FailureBehaviour::Deny, 3),
    ];
    for (behaviour, expected) in severities {
        assert_eq!(behaviour.severity(), expected);
    }

    let open_sources = EvidenceRequirement {
        minimum_assurance: AssuranceLevel::OrgAttested,
        accepted_sources: BTreeSet::new(),
    };
    let restricted = EvidenceRequirement {
        minimum_assurance: AssuranceLevel::OrgAttested,
        accepted_sources: str_set(&["gov-id", "org-sso"]),
    };

    let cases: [(&str, &EvidenceRequirement, AssuranceLevel, &str, bool); 6] = [
        (
            "below_min_open",
            &open_sources,
            AssuranceLevel::SelfDeclared,
            "any",
            false,
        ),
        (
            "at_min_open",
            &open_sources,
            AssuranceLevel::OrgAttested,
            "any",
            true,
        ),
        (
            "above_min_open",
            &open_sources,
            AssuranceLevel::ProviderVerified,
            "any",
            true,
        ),
        (
            "at_min_allowed_source",
            &restricted,
            AssuranceLevel::OrgAttested,
            "org-sso",
            true,
        ),
        (
            "above_min_disallowed_source",
            &restricted,
            AssuranceLevel::ProviderVerified,
            "self",
            false,
        ),
        (
            "below_min_allowed_source",
            &restricted,
            AssuranceLevel::SelfDeclared,
            "gov-id",
            false,
        ),
    ];

    for (name, req, level, source, expected) in cases {
        assert_eq!(req.accepts(level, source), expected, "case {name}");
    }
}

#[test]
fn spec_table_declaration_validation_and_succession() -> Result<(), DeclarationError> {
    let mut no_enforcement = sample_body(
        CapabilityKind::Residency,
        ScopeRef::Server("srv-1".to_owned()),
        &[],
        FailureBehaviour::Deny,
        AssuranceLevel::SelfDeclared,
        &[],
        true,
        1,
    );
    assert_eq!(
        BoundaryDeclaration::new(no_enforcement.clone()),
        Err(DeclarationError::EnabledWithoutEnforcement)
    );
    // Disabled with empty enforcement is allowed.
    no_enforcement.enabled = false;
    let disabled_decl = BoundaryDeclaration::new(no_enforcement)?;
    assert!(!disabled_decl.is_enabled());

    let zero_ver = sample_body(
        CapabilityKind::Residency,
        ScopeRef::Server("srv-1".to_owned()),
        &[EnforcementPoint::Login],
        FailureBehaviour::Warn,
        AssuranceLevel::SelfDeclared,
        &[],
        true,
        0,
    );
    assert_eq!(
        BoundaryDeclaration::new(zero_ver),
        Err(DeclarationError::InvalidVersion)
    );

    let blank_scope = sample_body(
        CapabilityKind::Residency,
        ScopeRef::World("   ".to_owned()),
        &[EnforcementPoint::Login],
        FailureBehaviour::Warn,
        AssuranceLevel::SelfDeclared,
        &[],
        true,
        1,
    );
    assert_eq!(
        BoundaryDeclaration::new(blank_scope),
        Err(DeclarationError::EmptyIdentity("scope"))
    );

    let mut blank_actor = sample_body(
        CapabilityKind::Residency,
        ScopeRef::World("w-1".to_owned()),
        &[EnforcementPoint::Login],
        FailureBehaviour::Warn,
        AssuranceLevel::SelfDeclared,
        &[],
        true,
        1,
    );
    blank_actor.declared_by = ActorId(" ".to_owned());
    assert_eq!(
        BoundaryDeclaration::new(blank_actor),
        Err(DeclarationError::EmptyIdentity("declared_by"))
    );

    let mut blank_data_ref = sample_body(
        CapabilityKind::Sanctions,
        ScopeRef::World("w-1".to_owned()),
        &[EnforcementPoint::Login],
        FailureBehaviour::Deny,
        AssuranceLevel::SelfDeclared,
        &[],
        true,
        1,
    );
    blank_data_ref.data_ref = Some(ListVersionRef {
        id: "  ".to_owned(),
        version: 1,
    });
    assert_eq!(
        BoundaryDeclaration::new(blank_data_ref),
        Err(DeclarationError::EmptyIdentity("data_ref"))
    );

    let v1 = BoundaryDeclaration::new(sample_body(
        CapabilityKind::Residency,
        ScopeRef::World("w-1".to_owned()),
        &[EnforcementPoint::Login],
        FailureBehaviour::Warn,
        AssuranceLevel::SelfDeclared,
        &[],
        true,
        1,
    ))?;
    let v2 = BoundaryDeclaration::new(sample_body(
        CapabilityKind::Residency,
        ScopeRef::World("w-1".to_owned()),
        &[EnforcementPoint::Login, EnforcementPoint::BlobStorage],
        FailureBehaviour::Deny,
        AssuranceLevel::OrgAttested,
        &[],
        true,
        2,
    ))?;
    let wrong_cap = BoundaryDeclaration::new(sample_body(
        CapabilityKind::Network,
        ScopeRef::World("w-1".to_owned()),
        &[EnforcementPoint::Login],
        FailureBehaviour::Warn,
        AssuranceLevel::SelfDeclared,
        &[],
        true,
        2,
    ))?;

    assert_eq!(v2.ensure_supersedes(&v1), Ok(()));
    assert_eq!(
        v1.ensure_supersedes(&v1),
        Err(DeclarationError::InvalidVersion)
    );
    assert_eq!(
        v1.ensure_supersedes(&v2),
        Err(DeclarationError::InvalidVersion)
    );
    assert_eq!(
        wrong_cap.ensure_supersedes(&v1),
        Err(DeclarationError::NotASuccessor)
    );
    Ok(())
}

#[test]
fn spec_table_effective_composition_narrowing_and_conflicts()
-> Result<(), Box<dyn std::error::Error>> {
    let disabled = BoundaryDeclaration::new(sample_body(
        CapabilityKind::Residency,
        ScopeRef::Server("srv-1".to_owned()),
        &[],
        FailureBehaviour::Deny,
        AssuranceLevel::ProviderVerified,
        &["src-a"],
        false,
        1,
    ))?;

    assert_eq!(
        effective(Some(&disabled), None, None)?,
        EffectiveBoundary {
            capability: None,
            enforcement: BTreeSet::new(),
            failure: None,
            minimum_assurance: None,
            accepted_sources: BTreeSet::new(),
        }
    );

    let srv = BoundaryDeclaration::new(sample_body(
        CapabilityKind::Residency,
        ScopeRef::Server("srv-1".to_owned()),
        &[EnforcementPoint::Login, EnforcementPoint::BlobStorage],
        FailureBehaviour::StepUp,
        AssuranceLevel::SelfDeclared,
        &["src-a", "src-b"],
        true,
        1,
    ))?;
    let world = BoundaryDeclaration::new(sample_body(
        CapabilityKind::Residency,
        ScopeRef::World("w-1".to_owned()),
        &[EnforcementPoint::Login, EnforcementPoint::RelayTransit],
        FailureBehaviour::Deny,
        AssuranceLevel::ProviderVerified,
        &["src-b", "src-c"],
        true,
        1,
    ))?;
    let user = BoundaryDeclaration::new(sample_body(
        CapabilityKind::Residency,
        ScopeRef::Account("u-1".to_owned()),
        &[EnforcementPoint::Login],
        FailureBehaviour::Warn,
        AssuranceLevel::OrgAttested,
        &[],
        true,
        1,
    ))?;

    assert_eq!(
        effective(Some(&srv), Some(&world), Some(&user))?,
        EffectiveBoundary {
            capability: Some(CapabilityKind::Residency),
            enforcement: BTreeSet::from([EnforcementPoint::Login]),
            failure: Some(FailureBehaviour::Deny),
            minimum_assurance: Some(AssuranceLevel::ProviderVerified),
            accepted_sources: str_set(&["src-b"]),
        }
    );

    let diff_cap = BoundaryDeclaration::new(sample_body(
        CapabilityKind::Citizenship,
        ScopeRef::World("w-2".to_owned()),
        &[EnforcementPoint::Login],
        FailureBehaviour::Warn,
        AssuranceLevel::SelfDeclared,
        &[],
        true,
        1,
    ))?;
    assert_eq!(
        effective(Some(&srv), Some(&diff_cap), None),
        Err(EffectiveConflict::CapabilityMismatch {
            scope: ScopeRef::World("w-2".to_owned()),
        })
    );

    let disjoint_surface = BoundaryDeclaration::new(sample_body(
        CapabilityKind::Residency,
        ScopeRef::World("w-3".to_owned()),
        &[EnforcementPoint::RelayTransit],
        FailureBehaviour::Warn,
        AssuranceLevel::SelfDeclared,
        &[],
        true,
        1,
    ))?;
    assert!(matches!(
        effective(Some(&srv), Some(&disjoint_surface), None),
        Err(EffectiveConflict::NoCommonEnforcement {
            denying: ScopeRef::World(_),
            wider: ScopeRef::Server(_),
            ..
        })
    ));

    let disjoint_sources = BoundaryDeclaration::new(sample_body(
        CapabilityKind::Residency,
        ScopeRef::World("w-4".to_owned()),
        &[EnforcementPoint::Login],
        FailureBehaviour::Warn,
        AssuranceLevel::SelfDeclared,
        &["src-z"],
        true,
        1,
    ))?;
    assert_eq!(
        effective(Some(&srv), Some(&disjoint_sources), None),
        Err(EffectiveConflict::NoCommonEvidenceSource {
            denying: ScopeRef::World("w-4".to_owned()),
            wider: ScopeRef::Server("srv-1".to_owned()),
        })
    );
    Ok(())
}

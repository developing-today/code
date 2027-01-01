#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! ABI drift-audit scope (Run 233, 2026-12-31T22:06:39Z):
//! Audited against `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`, and
//! `pkgs/id/examples/roc-stdio/platform.roc` at `fec6c7446fcf`.
//! This file is a pure Rust `id-core` boundary hop planes enforcement test suite with no FFI exports,
//! host shims, or Roc platform bindings; zero ABI drift found (Refs #20792, Refs #20785).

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
fn world_membership_requires_both_storage_and_processing_hop_planes() {
    let decl = BoundaryDeclaration::new(BoundaryDeclarationBody {
        capability: CapabilityKind::Residency,
        scope: ScopeRef::Server("srv".into()),
        subject_class: SubjectClass::User,
        evidence_req: EvidenceRequirement {
            minimum_assurance: BoundaryAssurance::OrgAttested,
            accepted_sources: BTreeSet::new(),
        },
        enforcement: std::iter::once(EnforcementPoint::WorldMembership).collect(),
        failure: FailureBehaviour::Deny,
        data_ref: None,
        enabled: true,
        version: 2,
        declared_by: ActorId("admin".into()),
        declared_at: 1,
    })
    .unwrap();
    let eff = effective(Some(&decl), None, None).unwrap();

    let mut pol = Policy::new(["root".to_owned()]);
    for pl in Plane::ALL {
        pol = pol
            .allow(pl, &["eu"], &["r"])
            .trust_evidence_source(pl, "cp");
    }

    // Supply only Storage claim; Processing hop is missing -> must deny.
    let storage_only = [SubjectEvidence {
        subject: "alice".into(),
        assurance: ResidencyAssurance::OrgAttested,
        basis: "att".into(),
        privacy_class: PrivacyClass::VerdictOnly,
        placement_evidence: Evidence {
            issuer: "root".into(),
            resource: ResourceId("r".into()),
            plane: Plane::Storage,
            jurisdiction: Jurisdiction("eu".into()),
            source: "cp".into(),
            expires_at: 100,
            serial: "1".into(),
            signature: vec![],
        },
    }];

    let res = check_surface(
        EnforcementPoint::WorldMembership,
        &eff,
        2,
        &ScopeRef::Server("srv".into()),
        &ActorId("admin".into()),
        "alice",
        &Scope::Scoped(pol),
        &storage_only,
        50,
        &OkVerifier,
    );
    assert!(matches!(res.outcome, FrameworkOutcome::Deny { .. }));
    assert!(res.log_entry.is_some());
}

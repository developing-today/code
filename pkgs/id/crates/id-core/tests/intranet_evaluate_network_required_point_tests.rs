#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::boundary::{
    ActorId, AssuranceLevel, BoundaryDeclaration, BoundaryDeclarationBody, CapabilityKind,
    EnforcementPoint, EvidenceRequirement, FailureBehaviour, ScopeRef, SubjectClass,
};
use id_core::intranet::{
    BreakGlassPolicy, ConsentModel, DegradedOutcome, EscrowPolicy, IntranetDeclaration,
    NetworkEvidence, NetworkMechanism, StepUpEvent, StepUpPolicy,
};
use std::collections::BTreeSet;

fn base_declaration() -> IntranetDeclaration {
    let boundary = BoundaryDeclaration::new(BoundaryDeclarationBody {
        capability: CapabilityKind::Network,
        scope: ScopeRef::Server("srv-b40".to_string()),
        subject_class: SubjectClass::Server,
        evidence_req: EvidenceRequirement {
            minimum_assurance: AssuranceLevel::SelfDeclared,
            accepted_sources: BTreeSet::new(),
        },
        enforcement: [EnforcementPoint::Login].into_iter().collect(),
        failure: FailureBehaviour::Deny,
        data_ref: None,
        enabled: true,
        version: 4,
        declared_by: ActorId("admin".to_string()),
        declared_at: 100,
    })
    .expect("valid boundary declaration");
    IntranetDeclaration {
        boundary: boundary.id,
        version: 4,
        satisfying: [
            NetworkMechanism::OverlayMembership,
            NetworkMechanism::SourceIp,
        ]
        .into_iter()
        .collect(),
        required_points: BTreeSet::new(),
        required: BTreeSet::new(),
        ip_ranges: vec!["10.0.0.0/8".to_string()],
        overlay_peers: ["peer-alice".to_string()].into_iter().collect(),
        mtls_identities: ["spiffe://corp.example/alice".to_string()]
            .into_iter()
            .collect(),
        idp_issuers: ["idp.corp.example".to_string()].into_iter().collect(),
        idp_min_assurance: AssuranceLevel::OrgAttested,
        failure: FailureBehaviour::Deny,
        step_up: StepUpPolicy {
            events: [StepUpEvent::AdminAction].into_iter().collect(),
            window_seconds: 600,
        },
        degraded: Some(DegradedOutcome::FailClosed),
        escrow: EscrowPolicy {
            consent: Some(ConsentModel::Standing),
            privacy: Vec::new(),
        },
        break_glass: Some(BreakGlassPolicy {
            role: "oncall-admin".to_string(),
        }),
    }
}

fn reachable(ev: NetworkEvidence) -> NetworkEvidence {
    NetworkEvidence {
        boundary_reachable: true,
        ..ev
    }
}
use id_core::intranet::{PredicateResult, evaluate_network};

#[test]
fn required_point_demands_every_required_mechanism() {
    let mut decl = base_declaration();
    decl.required_points
        .insert(EnforcementPoint::CapabilityGrant);
    decl.required.insert(NetworkMechanism::OverlayMembership);
    decl.required.insert(NetworkMechanism::MtlsIdentity);
    assert_eq!(decl.validate(), Ok(()));

    // Only one of the two required mechanisms offered -> Unsatisfied.
    let partial = evaluate_network(
        &decl,
        EnforcementPoint::CapabilityGrant,
        &reachable(NetworkEvidence {
            overlay_peer: Some("peer-alice".to_string()),
            ..Default::default()
        }),
    );
    assert!(matches!(partial, PredicateResult::Unsatisfied { .. }));

    // Neither offered -> Indeterminate.
    let empty = evaluate_network(
        &decl,
        EnforcementPoint::CapabilityGrant,
        &reachable(NetworkEvidence::default()),
    );
    assert!(matches!(empty, PredicateResult::Indeterminate { .. }));

    // Both satisfied -> Satisfied with strongest mechanism (MtlsIdentity).
    let full = evaluate_network(
        &decl,
        EnforcementPoint::CapabilityGrant,
        &reachable(NetworkEvidence {
            overlay_peer: Some("peer-alice".to_string()),
            mtls_identity: Some("spiffe://corp.example/alice".to_string()),
            ..Default::default()
        }),
    );
    assert_eq!(
        full,
        PredicateResult::Satisfied {
            mechanism: NetworkMechanism::MtlsIdentity
        }
    );
}

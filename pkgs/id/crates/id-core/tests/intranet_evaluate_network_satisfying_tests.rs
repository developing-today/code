#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use std::collections::BTreeSet;
use id_core::boundary::{
    ActorId, AssuranceLevel, BoundaryDeclaration, BoundaryDeclarationBody, CapabilityKind,
    EnforcementPoint, EvidenceRequirement, FailureBehaviour, ScopeRef, SubjectClass,
};
use id_core::intranet::{
    BreakGlassPolicy, ConsentModel, DegradedOutcome, EscrowPolicy, IntranetDeclaration,
    NetworkEvidence, NetworkMechanism, StepUpEvent, StepUpPolicy,
};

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
use id_core::intranet::{IdpAssertionEvidence, PredicateResult, evaluate_network};

#[test]
fn non_required_point_accepts_any_declared_satisfying_mechanism() {
    let mut decl = base_declaration();
    decl.satisfying.insert(NetworkMechanism::MtlsIdentity);
    decl.satisfying.insert(NetworkMechanism::IdpAssertion);

    let via_ip = evaluate_network(
        &decl,
        EnforcementPoint::Login,
        &reachable(NetworkEvidence {
            source_ip: Some("10.2.3.4".parse().unwrap()),
            ..Default::default()
        }),
    );
    assert_eq!(
        via_ip,
        PredicateResult::Satisfied {
            mechanism: NetworkMechanism::SourceIp
        }
    );

    let via_mtls = evaluate_network(
        &decl,
        EnforcementPoint::Login,
        &reachable(NetworkEvidence {
            mtls_identity: Some("spiffe://corp.example/alice".to_string()),
            ..Default::default()
        }),
    );
    assert_eq!(
        via_mtls,
        PredicateResult::Satisfied {
            mechanism: NetworkMechanism::MtlsIdentity
        }
    );

    // IdP assertion below minimum assurance fails as Unsatisfied.
    let weak_idp = evaluate_network(
        &decl,
        EnforcementPoint::Login,
        &reachable(NetworkEvidence {
            idp_assertion: Some(IdpAssertionEvidence {
                issuer: "idp.corp.example".to_string(),
                assurance: AssuranceLevel::SelfDeclared,
            }),
            ..Default::default()
        }),
    );
    assert!(matches!(weak_idp, PredicateResult::Unsatisfied { .. }));

    // Strong IdP assertion from trusted issuer satisfies.
    let strong_idp = evaluate_network(
        &decl,
        EnforcementPoint::Login,
        &reachable(NetworkEvidence {
            idp_assertion: Some(IdpAssertionEvidence {
                issuer: "idp.corp.example".to_string(),
                assurance: AssuranceLevel::OrgAttested,
            }),
            ..Default::default()
        }),
    );
    assert_eq!(
        strong_idp,
        PredicateResult::Satisfied {
            mechanism: NetworkMechanism::IdpAssertion
        }
    );
}

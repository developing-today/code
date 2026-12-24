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
use id_core::intranet::{BreakGlass, BreakGlassError};

#[test]
fn break_glass_enforces_opt_in_role_and_always_logs_loudly() {
    let mut disabled = base_declaration();
    disabled.break_glass = None;
    assert_eq!(
        BreakGlass::use_by(&disabled, "alice", "oncall-admin", 200),
        Err(BreakGlassError::NotEnabled)
    );

    let enabled = base_declaration();
    assert_eq!(
        BreakGlass::use_by(&enabled, "alice", "viewer", 200),
        Err(BreakGlassError::WrongRole)
    );

    let (used, log) = BreakGlass::use_by(&enabled, "alice", "oncall-admin", 200).unwrap();
    assert_eq!(used.actor, "alice");
    assert_eq!(used.role, "oncall-admin");
    assert_eq!(used.at, 200);
    assert_eq!(used.declaration_version, enabled.version);

    assert_eq!(log.actor, used.actor);
    assert_eq!(log.role, used.role);
    assert_eq!(log.at, used.at);
    assert_eq!(log.declaration_version, used.declaration_version);
    assert!(log.loud);
}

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
use id_core::boundary_surfaces::FrameworkOutcome;
use id_core::intranet::{BreakGlass, gate_generic_activity};

#[test]
fn unreachable_boundary_applies_declared_degraded_outcome_and_logs() {
    let scope = ScopeRef::Server("srv-b40".to_string());
    let actor = ActorId("alice".to_string());
    let unreachable = NetworkEvidence {
        boundary_reachable: false,
        ..Default::default()
    };

    // FailClosed without break-glass -> Deny + log.
    let decl_closed = base_declaration();
    let res = gate_generic_activity(
        &decl_closed,
        &scope,
        &actor,
        EnforcementPoint::Login,
        &unreachable,
        None,
        false,
        None,
        500,
    );
    assert!(matches!(res.outcome, FrameworkOutcome::Deny { .. }));
    assert!(res.log_entry.is_some());

    // FailClosed with valid BreakGlassUse -> Allow + log.
    let (bg_use, _) = BreakGlass::use_by(&decl_closed, "alice", "oncall-admin", 500).unwrap();
    let res_bg = gate_generic_activity(
        &decl_closed,
        &scope,
        &actor,
        EnforcementPoint::Login,
        &unreachable,
        None,
        false,
        Some(&bg_use),
        500,
    );
    assert_eq!(res_bg.outcome, FrameworkOutcome::Allow);
    assert!(res_bg.log_entry.is_some());

    // FailOpen -> Allow + log.
    let mut decl_open = base_declaration();
    decl_open.degraded = Some(DegradedOutcome::FailOpen);
    let res_open = gate_generic_activity(
        &decl_open,
        &scope,
        &actor,
        EnforcementPoint::Login,
        &unreachable,
        None,
        false,
        None,
        501,
    );
    assert_eq!(res_open.outcome, FrameworkOutcome::Allow);
    assert!(res_open.log_entry.is_some());

    // RequireStepUp -> StepUp + log.
    let mut decl_step = base_declaration();
    decl_step.degraded = Some(DegradedOutcome::RequireStepUp);
    let res_step = gate_generic_activity(
        &decl_step,
        &scope,
        &actor,
        EnforcementPoint::Login,
        &unreachable,
        None,
        false,
        None,
        502,
    );
    assert!(matches!(res_step.outcome, FrameworkOutcome::StepUp { .. }));
    assert!(res_step.log_entry.is_some());
}

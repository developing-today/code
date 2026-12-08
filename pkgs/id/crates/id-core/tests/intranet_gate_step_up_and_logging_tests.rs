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
use id_core::intranet::gate_generic_activity;

#[test]
fn gate_plain_allow_is_unlogged_and_step_up_trigger_gates_and_logs() {
    let decl = base_declaration();
    let scope = ScopeRef::Server("srv-b40".to_string());
    let actor = ActorId("alice".to_string());
    let ev = reachable(NetworkEvidence {
        overlay_peer: Some("peer-alice".to_string()),
        ..Default::default()
    });

    // Plain allow without trigger -> no log entry.
    let plain = gate_generic_activity(
        &decl,
        &scope,
        &actor,
        EnforcementPoint::Login,
        &ev,
        None,
        false,
        None,
        900,
    );
    assert_eq!(plain.outcome, FrameworkOutcome::Allow);
    assert!(plain.log_entry.is_none());

    // Declared trigger with no live window -> StepUp + logged without raw peer id.
    let stepped = gate_generic_activity(
        &decl,
        &scope,
        &actor,
        EnforcementPoint::CapabilityGrant,
        &ev,
        Some(StepUpEvent::AdminAction),
        false,
        None,
        901,
    );
    assert!(matches!(stepped.outcome, FrameworkOutcome::StepUp { .. }));
    let log = stepped.log_entry.expect("step-up must be logged");
    let serialized = serde_json::to_string(&log).unwrap();
    assert!(!serialized.contains("peer-alice"));

    // Same trigger with live window -> Allow and no log entry.
    let live = gate_generic_activity(
        &decl,
        &scope,
        &actor,
        EnforcementPoint::CapabilityGrant,
        &ev,
        Some(StepUpEvent::AdminAction),
        true,
        None,
        902,
    );
    assert_eq!(live.outcome, FrameworkOutcome::Allow);
    assert!(live.log_entry.is_none());
}

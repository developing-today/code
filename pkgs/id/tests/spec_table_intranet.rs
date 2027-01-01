//! Spec-derived table tests for `id_core::intranet`.
//!
//! Covers `NetworkMechanism`, `StepUpEvent`, `ip_in_cidr`, `IntranetDeclaration::validate`,
//! `Escrow` consent/revocation rules, and `BreakGlass::use_by` loud logging.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;
use std::net::IpAddr;

use id_core::boundary::{AssuranceLevel, BoundaryDeclaration, EnforcementPoint, FailureBehaviour};
use id_core::intranet::{
    Assertion, BreakGlass, BreakGlassError, BreakGlassPolicy, ConsentModel, DegradedOutcome,
    Escrow, EscrowError, EscrowPolicy, IntranetDeclaration, IntranetError, NetworkEvidence,
    NetworkMechanism, PrivacyRule, StepUpEvent, StepUpPolicy, ip_in_cidr,
};

fn base_declaration() -> IntranetDeclaration {
    IntranetDeclaration {
        boundary: BoundaryDeclaration::default().id,
        version: 1,
        satisfying: [NetworkMechanism::MtlsIdentity].into_iter().collect(),
        required_points: BTreeSet::new(),
        required: BTreeSet::new(),
        ip_ranges: vec!["10.0.0.0/8".to_owned()],
        overlay_peers: BTreeSet::new(),
        mtls_identities: ["alice@corp.example".to_owned()].into_iter().collect(),
        idp_issuers: BTreeSet::new(),
        idp_min_assurance: AssuranceLevel::OrgAttested,
        failure: FailureBehaviour::Deny,
        step_up: StepUpPolicy::default(),
        degraded: Some(DegradedOutcome::FailClosed),
        escrow: EscrowPolicy {
            consent: Some(ConsentModel::PerUse),
            privacy: vec![PrivacyRule {
                claim_kind: "dept".to_owned(),
                reader: "hr-audit".to_owned(),
            }],
        },
        break_glass: Some(BreakGlassPolicy {
            role: "sec-oncall".to_owned(),
        }),
    }
}

#[test]
fn network_mechanism_step_up_event_and_cidr_tables() {
    let mechs = [
        (NetworkMechanism::SourceIp, "source_ip", true),
        (
            NetworkMechanism::OverlayMembership,
            "overlay_membership",
            false,
        ),
        (NetworkMechanism::MtlsIdentity, "mtls_identity", false),
        (NetworkMechanism::IdpAssertion, "idp_assertion", false),
    ];
    for (m, name, is_ip) in mechs {
        assert_eq!(m.name(), name);
        assert_eq!(m.is_ip(), is_ip);
    }

    assert_eq!(StepUpEvent::NewNetwork.name(), "new_network");
    assert_eq!(
        StepUpEvent::PrivilegeEscalation.name(),
        "privilege_escalation"
    );
    assert_eq!(StepUpEvent::AdminAction.name(), "admin_action");

    let cidr_cases = [
        ("10.1.2.3", "10.0.0.0/8", true),
        ("192.168.1.5", "10.0.0.0/8", false),
        ("192.168.1.5", "192.168.1.0/24", true),
        ("fd00::1", "fd00::/8", true),
        ("2001:db8::1", "fd00::/8", false),
        ("10.0.0.1", "not-a-cidr", false),
    ];
    for (raw_ip, cidr, expected) in cidr_cases {
        let ip: IpAddr = raw_ip.parse().expect("valid IP");
        assert_eq!(ip_in_cidr(ip, cidr), expected, "ip={raw_ip} cidr={cidr}");
    }

    let ip_only = NetworkEvidence {
        source_ip: Some("10.0.0.5".parse().expect("ip")),
        ..NetworkEvidence::default()
    };
    assert!(ip_only.ip_only());
    assert!(ip_only.any_offered());
    assert!(!NetworkEvidence::default().any_offered());
}

#[test]
fn intranet_declaration_validation_error_matrix() {
    let valid = base_declaration();
    assert!(valid.validate().is_ok());

    let mut missing_degraded = base_declaration();
    missing_degraded.degraded = None;
    assert_eq!(
        missing_degraded.validate(),
        Err(IntranetError::MissingDegradedOutcome)
    );

    let mut no_mech = base_declaration();
    no_mech.satisfying.clear();
    assert_eq!(
        no_mech.validate(),
        Err(IntranetError::NoSatisfyingMechanism)
    );

    let mut req_point_empty = base_declaration();
    req_point_empty
        .required_points
        .insert(EnforcementPoint::Login);
    assert_eq!(
        req_point_empty.validate(),
        Err(IntranetError::RequiredPointWithoutMechanisms)
    );

    let mut step_up_no_window = base_declaration();
    step_up_no_window.step_up = StepUpPolicy {
        events: [StepUpEvent::AdminAction].into_iter().collect(),
        window_seconds: 0,
    };
    assert_eq!(
        step_up_no_window.validate(),
        Err(IntranetError::StepUpEventWithoutDuration)
    );
}

#[test]
fn escrow_consent_revocation_and_break_glass_rules() {
    let decl = base_declaration();
    assert!(decl.escrow.value_disclosure_authorized("dept", "hr-audit"));
    assert!(!decl.escrow.value_disclosure_authorized("dept", "other"));

    let assertion = Assertion {
        subject: "alice".to_owned(),
        claim_kind: "dept".to_owned(),
        assurance: AssuranceLevel::ProviderVerified,
        issuer: "idp.corp".to_owned(),
        recipient: "svc.corp".to_owned(),
        opaque_ref: "ref-001".to_owned(),
    };

    let mut escrow = Escrow::default();

    // Missing consent fails closed.
    let no_consent = EscrowPolicy {
        consent: None,
        privacy: Vec::new(),
    };
    assert_eq!(
        escrow.proxy_assertion(&no_consent, 1, &assertion, true, 100),
        Err(EscrowError::NoConsentConfigured)
    );

    // Per-use consent without approval fails closed.
    assert_eq!(
        escrow.proxy_assertion(&decl.escrow, 1, &assertion, false, 100),
        Err(EscrowError::ConsentRequired)
    );

    // Approved per-use proxy records an audit entry.
    let audit = escrow
        .proxy_assertion(&decl.escrow, 1, &assertion, true, 100)
        .expect("approved proxy");
    assert_eq!(audit.subject, "alice");
    assert_eq!(escrow.audit_for("alice").len(), 1);

    // Revoking blocks further proxy uses.
    escrow.revoke("alice");
    assert!(escrow.is_revoked("alice"));
    assert_eq!(
        escrow.proxy_assertion(&decl.escrow, 1, &assertion, true, 200),
        Err(EscrowError::Revoked)
    );

    // Break-glass checks role and emits loud log entry.
    assert_eq!(
        BreakGlass::use_by(&decl, "bob", "wrong-role", 300),
        Err(BreakGlassError::WrongRole)
    );
    let (record, log) = BreakGlass::use_by(&decl, "bob", "sec-oncall", 300).expect("break glass");
    assert_eq!(record.actor, "bob");
    assert_eq!(record.role, "sec-oncall");
    assert!(log.loud);

    let mut no_bg = base_declaration();
    no_bg.break_glass = None;
    assert_eq!(
        BreakGlass::use_by(&no_bg, "bob", "sec-oncall", 300),
        Err(BreakGlassError::NotEnabled)
    );
}

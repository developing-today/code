//! Integration tests for `id_events::residency_routes` covering
//! `FederationGate`, `RelayGate`, `MetadataGate`, `CrossBoundaryConsent`, and
//! `RouteDeny`/`RouteDecision` invariants.
//!
//! Refs #5529.

use std::collections::BTreeSet;
use std::sync::Arc;

use id_core::residency::{
    Decision, DenyReason, Evidence, EvidenceVerifier, Jurisdiction, Plane, Policy, ResourceId,
    Scope,
};
use id_events::residency_routes::{
    CrossBoundaryConsent, FederationGate, MetadataGate, MetadataKind, RelayGate, RouteDecision,
    RouteDeny, TransportRequirement,
};

const NOW: u64 = 2_000_000;

struct TestVerifier {
    revoked_serial: Option<String>,
}

impl EvidenceVerifier for TestVerifier {
    fn signature_valid(&self, _evidence: &Evidence) -> bool {
        true
    }

    fn revoked(&self, evidence: &Evidence) -> bool {
        self.revoked_serial.as_deref() == Some(evidence.serial.as_str())
    }
}

fn make_evidence(resource: &str, plane: Plane, jurisdiction: &str, expires_at: u64) -> Evidence {
    Evidence {
        issuer: "operator-ca".to_owned(),
        resource: ResourceId(resource.to_owned()),
        plane,
        jurisdiction: Jurisdiction(jurisdiction.to_owned()),
        source: "provider-control-plane".to_owned(),
        expires_at,
        serial: format!("{resource}-serial"),
        signature: vec![7],
    }
}

fn eu_scope() -> Scope {
    let policy = Policy::new(["operator-ca".to_owned()])
        .allow(
            Plane::Storage,
            &["eu"],
            &["eu-store", "peer-eu-store", "us-store"],
        )
        .allow(Plane::Transport, &["eu"], &["relay-eu-1", "relay-eu-2"])
        .allow(Plane::Metadata, &["eu"], &["telemetry-eu"])
        .trust_evidence_source(Plane::Storage, "provider-control-plane")
        .trust_evidence_source(Plane::Transport, "provider-control-plane")
        .trust_evidence_source(Plane::Metadata, "provider-control-plane");
    Scope::Scoped(policy)
}

fn projection() -> BTreeSet<ResourceId> {
    [ResourceId("world-docs".to_owned())].into_iter().collect()
}

#[test]
fn route_deny_classes_and_route_decision_conversions() {
    let cases = [
        (RouteDeny::Residency(Vec::new()), "residency"),
        (RouteDeny::EmptyProjection, "empty_projection"),
        (
            RouteDeny::CrossBoundaryWithoutConsent,
            "cross_boundary_without_consent",
        ),
        (
            RouteDeny::CrossBoundaryNotDisclosed,
            "cross_boundary_not_disclosed",
        ),
        (RouteDeny::NoRelayAvailable, "no_relay_available"),
        (RouteDeny::NoApprovedRelay, "no_approved_relay"),
        (
            RouteDeny::DirectRouteInsufficient,
            "direct_route_insufficient",
        ),
        (
            RouteDeny::MetadataDestinationNotDeclared,
            "metadata_destination_not_declared",
        ),
    ];
    let mut seen = BTreeSet::new();
    for (deny, expected_class) in cases {
        assert_eq!(deny.class(), expected_class);
        assert!(seen.insert(expected_class));
        let dec = RouteDecision::Deny(deny.clone());
        assert!(dec.is_deny());
        assert!(!dec.is_allow());
        assert_eq!(dec.deny_reason(), Some(&deny));
    }

    let allow = RouteDecision::from(Decision::Allow);
    assert!(allow.is_allow());
    assert!(!allow.is_deny());
    assert_eq!(allow.deny_reason(), None);

    let denied = RouteDecision::from(Decision::Deny(vec![DenyReason::Expired(Plane::Storage)]));
    assert!(matches!(
        denied,
        RouteDecision::Deny(RouteDeny::Residency(ref reasons))
            if reasons == &[DenyReason::Expired(Plane::Storage)]
    ));
}

#[test]
fn federation_cross_boundary_consent_matrix_enforces_disclosure_and_scope() {
    let complete_consent = CrossBoundaryConsent {
        jurisdictions: [Jurisdiction("us".to_owned())].into_iter().collect(),
        resources: [ResourceId("us-store".to_owned())].into_iter().collect(),
        participant_consent: true,
        disclosed: true,
    };
    assert!(complete_consent.is_complete());

    let undisclosed = CrossBoundaryConsent {
        disclosed: false,
        ..complete_consent.clone()
    };
    assert!(!undisclosed.is_complete());

    let no_participant = CrossBoundaryConsent {
        participant_consent: false,
        ..complete_consent.clone()
    };
    assert!(!no_participant.is_complete());

    let empty_resources = CrossBoundaryConsent {
        resources: BTreeSet::new(),
        ..complete_consent.clone()
    };
    assert!(!empty_resources.is_complete());

    let base_gate = FederationGate {
        scope: eu_scope(),
        destination_store: ResourceId("us-store".to_owned()),
        destination_evidence: vec![make_evidence("us-store", Plane::Storage, "us", NOW + 600)],
        cross_boundary: None,
        verifier: Arc::new(TestVerifier {
            revoked_serial: None,
        }),
    };

    // Empty projection always denies before consent evaluation.
    assert_eq!(
        base_gate.admit_replication(&BTreeSet::new(), NOW),
        RouteDecision::Deny(RouteDeny::EmptyProjection)
    );
    // Missing consent denies cross-boundary replication.
    assert_eq!(
        base_gate.admit_replication(&projection(), NOW),
        RouteDecision::Deny(RouteDeny::CrossBoundaryWithoutConsent)
    );

    // Incomplete disclosure or missing participant consent yields CrossBoundaryNotDisclosed.
    let gate_undisclosed = FederationGate {
        cross_boundary: Some(undisclosed),
        ..base_gate
    };
    assert_eq!(
        gate_undisclosed.admit_replication(&projection(), NOW),
        RouteDecision::Deny(RouteDeny::CrossBoundaryNotDisclosed)
    );

    // Complete consent naming both jurisdiction and destination store admits valid evidence.
    let gate_consented = FederationGate {
        scope: eu_scope(),
        destination_store: ResourceId("us-store".to_owned()),
        destination_evidence: vec![make_evidence("us-store", Plane::Storage, "us", NOW + 600)],
        cross_boundary: Some(complete_consent.clone()),
        verifier: Arc::new(TestVerifier {
            revoked_serial: None,
        }),
    };
    assert!(
        gate_consented
            .admit_replication(&projection(), NOW)
            .is_allow()
    );

    // Even with complete consent, expired evidence is denied at the residency evaluator.
    let gate_expired = FederationGate {
        scope: eu_scope(),
        destination_store: ResourceId("us-store".to_owned()),
        destination_evidence: vec![make_evidence("us-store", Plane::Storage, "us", NOW - 1)],
        cross_boundary: Some(complete_consent),
        verifier: Arc::new(TestVerifier {
            revoked_serial: None,
        }),
    };
    assert!(matches!(
        gate_expired.admit_replication(&projection(), NOW),
        RouteDecision::Deny(RouteDeny::Residency(_))
    ));
}

#[test]
fn relay_gate_preference_order_and_direct_route_policy() {
    let empty_gate = RelayGate {
        scope: eu_scope(),
        candidates: Vec::new(),
        evidence: Vec::new(),
        requirement: TransportRequirement::RelayOrDirect,
        verifier: Arc::new(TestVerifier {
            revoked_serial: None,
        }),
    };
    assert_eq!(
        empty_gate.select_relay(NOW),
        Err(RouteDeny::NoRelayAvailable)
    );
    assert!(empty_gate.admit_direct().is_allow());

    let managed_gate = RelayGate {
        scope: eu_scope(),
        candidates: vec![
            ResourceId("relay-unknown".to_owned()),
            ResourceId("relay-eu-1".to_owned()),
            ResourceId("relay-eu-2".to_owned()),
        ],
        evidence: vec![
            make_evidence("relay-eu-1", Plane::Transport, "eu", NOW + 600),
            make_evidence("relay-eu-2", Plane::Transport, "eu", NOW + 600),
        ],
        requirement: TransportRequirement::ManagedRouteProven,
        verifier: Arc::new(TestVerifier {
            revoked_serial: Some("relay-eu-1-serial".to_owned()),
        }),
    };
    // Skips unevidenced relay-unknown and revoked relay-eu-1, selecting relay-eu-2.
    assert_eq!(
        managed_gate.select_relay(NOW),
        Ok(ResourceId("relay-eu-2".to_owned()))
    );
    // ManagedRouteProven forbids falling back to direct mode.
    assert_eq!(
        managed_gate.admit_direct(),
        RouteDecision::Deny(RouteDeny::DirectRouteInsufficient)
    );

    // Unscoped selects the first candidate without evaluating residency evidence.
    let unscoped_gate = RelayGate {
        scope: Scope::Unscoped,
        candidates: vec![ResourceId("relay-any".to_owned())],
        evidence: Vec::new(),
        requirement: TransportRequirement::RelayOrDirect,
        verifier: Arc::new(TestVerifier {
            revoked_serial: None,
        }),
    };
    assert_eq!(
        unscoped_gate.select_relay(NOW),
        Ok(ResourceId("relay-any".to_owned()))
    );
}

#[test]
fn metadata_gate_enforces_declared_destinations_across_all_kinds() {
    let kinds = [
        (MetadataKind::Discovery, "discovery"),
        (MetadataKind::Telemetry, "telemetry"),
        (MetadataKind::Logs, "logs"),
    ];
    for (kind, expected) in kinds {
        assert_eq!(kind.as_str(), expected);
    }

    let undeclared = MetadataGate {
        scope: eu_scope(),
        destination: ResourceId("relay-eu-1".to_owned()),
        evidence: vec![make_evidence(
            "relay-eu-1",
            Plane::Metadata,
            "eu",
            NOW + 600,
        )],
        verifier: Arc::new(TestVerifier {
            revoked_serial: None,
        }),
    };
    let declared_ok = MetadataGate {
        scope: eu_scope(),
        destination: ResourceId("telemetry-eu".to_owned()),
        evidence: vec![make_evidence(
            "telemetry-eu",
            Plane::Metadata,
            "eu",
            NOW + 600,
        )],
        verifier: Arc::new(TestVerifier {
            revoked_serial: None,
        }),
    };
    let declared_revoked = MetadataGate {
        scope: eu_scope(),
        destination: ResourceId("telemetry-eu".to_owned()),
        evidence: vec![make_evidence(
            "telemetry-eu",
            Plane::Metadata,
            "eu",
            NOW + 600,
        )],
        verifier: Arc::new(TestVerifier {
            revoked_serial: Some("telemetry-eu-serial".to_owned()),
        }),
    };
    let unscoped = MetadataGate {
        scope: Scope::Unscoped,
        destination: ResourceId("external-sink".to_owned()),
        evidence: Vec::new(),
        verifier: Arc::new(TestVerifier {
            revoked_serial: None,
        }),
    };

    for (kind, _) in kinds {
        assert_eq!(
            undeclared.admit_egress(kind, NOW),
            RouteDecision::Deny(RouteDeny::MetadataDestinationNotDeclared)
        );
        assert!(declared_ok.admit_egress(kind, NOW).is_allow());
        assert!(matches!(
            declared_revoked.admit_egress(kind, NOW),
            RouteDecision::Deny(RouteDeny::Residency(_))
        ));
        assert!(unscoped.admit_egress(kind, NOW).is_allow());
    }
}

//! Residency route telemetry labels, cross-boundary consent completeness,
//! relay transport requirements, and metadata egress gate hardening tests
//! for `id-events` (Refs #4405).

use std::collections::BTreeSet;
use std::sync::Arc;

use id_core::residency::{
    Evidence, EvidenceVerifier, Jurisdiction, Plane, Policy, ResourceId, Scope,
};
use id_events::residency_routes::{
    CrossBoundaryConsent, FederationGate, MetadataGate, MetadataKind, RelayGate, RouteDecision,
    RouteDeny, TransportRequirement,
};

#[derive(Debug)]
struct StaticVerifier;

impl EvidenceVerifier for StaticVerifier {
    fn signature_valid(&self, _evidence: &Evidence) -> bool {
        true
    }

    fn revoked(&self, _evidence: &Evidence) -> bool {
        false
    }
}

#[test]
fn route_deny_classes_and_decision_accessors_are_stable_for_observability() {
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

    for (deny, expected_class) in cases {
        assert_eq!(deny.class(), expected_class);
        let decision = RouteDecision::Deny(deny.clone());
        assert!(decision.is_deny());
        assert!(!decision.is_allow());
        assert_eq!(decision.deny_reason(), Some(&deny));
    }

    let allow = RouteDecision::Allow;
    assert!(allow.is_allow());
    assert!(!allow.is_deny());
    assert_eq!(allow.deny_reason(), None);
}

#[test]
fn cross_boundary_consent_requires_all_four_fields_to_be_complete() {
    let mut consent = CrossBoundaryConsent::default();
    assert!(!consent.is_complete());

    consent.jurisdictions.insert(Jurisdiction("eu".to_owned()));
    assert!(!consent.is_complete());

    consent
        .resources
        .insert(ResourceId("store-eu-2".to_owned()));
    assert!(!consent.is_complete());

    consent.participant_consent = true;
    assert!(!consent.is_complete());

    consent.disclosed = true;
    assert!(consent.is_complete());

    consent.participant_consent = false;
    assert!(!consent.is_complete());
}

#[test]
fn metadata_and_relay_gates_enforce_declared_destinations_and_transport_policy() {
    assert_eq!(MetadataKind::Discovery.as_str(), "discovery");
    assert_eq!(MetadataKind::Telemetry.as_str(), "telemetry");
    assert_eq!(MetadataKind::Logs.as_str(), "logs");

    let scoped_policy = Policy::new(["operator-ca".to_owned()]).allow(
        Plane::Metadata,
        &["eu"],
        &["sink-eu-declared"],
    );

    let undeclared_meta = MetadataGate {
        scope: Scope::Scoped(scoped_policy),
        destination: ResourceId("sink-undeclared".to_owned()),
        evidence: Vec::new(),
        verifier: Arc::new(StaticVerifier),
    };
    for kind in [
        MetadataKind::Discovery,
        MetadataKind::Telemetry,
        MetadataKind::Logs,
    ] {
        assert_eq!(
            undeclared_meta.admit_egress(kind, 1_000),
            RouteDecision::Deny(RouteDeny::MetadataDestinationNotDeclared)
        );
    }

    let relay_gate = RelayGate {
        scope: Scope::Unscoped,
        candidates: Vec::new(),
        evidence: Vec::new(),
        requirement: TransportRequirement::ManagedRouteProven,
        verifier: Arc::new(StaticVerifier),
    };
    assert_eq!(
        relay_gate.admit_direct(),
        RouteDecision::Deny(RouteDeny::DirectRouteInsufficient)
    );
    assert_eq!(
        relay_gate.select_relay(1_000),
        Err(RouteDeny::NoRelayAvailable)
    );

    let fed_gate = FederationGate {
        scope: Scope::Scoped(Policy::new(["operator-ca".to_owned()]).allow(
            Plane::Storage,
            &["eu"],
            &["store-eu-1"],
        )),
        destination_store: ResourceId("store-eu-1".to_owned()),
        destination_evidence: Vec::new(),
        cross_boundary: None,
        verifier: Arc::new(StaticVerifier),
    };
    let empty_projection = BTreeSet::new();
    assert_eq!(
        fed_gate.admit_replication(&empty_projection, 1_000),
        RouteDecision::Deny(RouteDeny::EmptyProjection)
    );
}

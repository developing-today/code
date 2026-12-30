//! Integration tests for `id_events::residency_routes` federation, relay,
//! and metadata egress residency gates (Refs #5529, #3398).

use std::collections::BTreeSet;
use std::sync::Arc;

use id_core::residency::{Evidence, EvidenceVerifier, Jurisdiction, Plane, Policy, ResourceId, Scope};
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
        issuer: String::from("fleet-ca"),
        resource: ResourceId(String::from(resource)),
        plane,
        jurisdiction: Jurisdiction(String::from(jurisdiction)),
        source: String::from("operator-inventory"),
        expires_at,
        serial: format!("{resource}-sn1"),
        signature: vec![7, 8, 9],
    }
}

fn scoped_eu_policy() -> Scope {
    let policy = Policy::new([String::from("fleet-ca")])
        .allow(Plane::Storage, &["eu"], &["eu-store-a", "eu-store-b"])
        .allow(Plane::Transport, &["eu"], &["relay-eu-1", "relay-eu-2"])
        .allow(Plane::Metadata, &["eu"], &["telemetry-eu"])
        .trust_evidence_source(Plane::Storage, "operator-inventory")
        .trust_evidence_source(Plane::Transport, "operator-inventory")
        .trust_evidence_source(Plane::Metadata, "operator-inventory");
    Scope::Scoped(policy)
}

fn single_projection(name: &str) -> BTreeSet<ResourceId> {
    [ResourceId(String::from(name))].into_iter().collect()
}

#[test]
fn route_deny_classes_and_metadata_kind_labels_are_stable() {
    let expected = [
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
    for (deny, label) in expected {
        assert_eq!(deny.class(), label);
        let decision = RouteDecision::Deny(deny.clone());
        assert!(decision.is_deny());
        assert!(!decision.is_allow());
        assert_eq!(decision.deny_reason(), Some(&deny));
    }

    assert!(RouteDecision::Allow.is_allow());
    assert!(!RouteDecision::Allow.is_deny());
    assert_eq!(RouteDecision::Allow.deny_reason(), None);

    assert_eq!(MetadataKind::Discovery.as_str(), "discovery");
    assert_eq!(MetadataKind::Telemetry.as_str(), "telemetry");
    assert_eq!(MetadataKind::Logs.as_str(), "logs");
}

#[test]
fn federation_gate_enforces_partitioning_and_cross_boundary_consent() {
    let empty: BTreeSet<ResourceId> = BTreeSet::new();
    let proj = single_projection("world-notes");

    let mut gate = FederationGate {
        scope: scoped_eu_policy(),
        destination_store: ResourceId(String::from("eu-store-a")),
        destination_evidence: vec![make_evidence(
            "eu-store-a",
            Plane::Storage,
            "eu",
            NOW + 600,
        )],
        cross_boundary: None,
        verifier: Arc::new(TestVerifier {
            revoked_serial: None,
        }),
    };

    // Empty projection is rejected even for an in-partition destination.
    assert_eq!(
        gate.admit_replication(&empty, NOW),
        RouteDecision::Deny(RouteDeny::EmptyProjection)
    );
    assert_eq!(gate.admit_replication(&proj, NOW), RouteDecision::Allow);

    // Out-of-partition store without consent is denied.
    gate.destination_store = ResourceId(String::from("us-store-1"));
    gate.destination_evidence = vec![make_evidence(
        "us-store-1",
        Plane::Storage,
        "us",
        NOW + 600,
    )];
    assert_eq!(
        gate.admit_replication(&proj, NOW),
        RouteDecision::Deny(RouteDeny::CrossBoundaryWithoutConsent)
    );

    // Consent without disclosure is denied as CrossBoundaryNotDisclosed.
    let mut consent = CrossBoundaryConsent {
        jurisdictions: [Jurisdiction(String::from("us"))].into_iter().collect(),
        resources: [ResourceId(String::from("us-store-1"))].into_iter().collect(),
        participant_consent: true,
        disclosed: false,
    };
    assert!(!consent.is_complete());
    gate.cross_boundary = Some(consent.clone());
    assert_eq!(
        gate.admit_replication(&proj, NOW),
        RouteDecision::Deny(RouteDeny::CrossBoundaryNotDisclosed)
    );

    // Complete consent admits the named cross-boundary destination.
    consent.disclosed = true;
    assert!(consent.is_complete());
    gate.cross_boundary = Some(consent);
    assert_eq!(gate.admit_replication(&proj, NOW), RouteDecision::Allow);

    // Expired evidence still fails residency evaluation even with complete consent.
    gate.destination_evidence = vec![make_evidence(
        "us-store-1",
        Plane::Storage,
        "us",
        NOW - 1,
    )];
    assert!(matches!(
        gate.admit_replication(&proj, NOW),
        RouteDecision::Deny(RouteDeny::Residency(_))
    ));
}

#[test]
fn relay_gate_selects_first_approved_relay_and_enforces_direct_requirement() {
    let empty_gate = RelayGate {
        scope: scoped_eu_policy(),
        candidates: Vec::new(),
        evidence: Vec::new(),
        requirement: TransportRequirement::ManagedRouteProven,
        verifier: Arc::new(TestVerifier {
            revoked_serial: None,
        }),
    };
    assert_eq!(empty_gate.select_relay(NOW), Err(RouteDeny::NoRelayAvailable));
    assert_eq!(
        empty_gate.admit_direct(),
        RouteDecision::Deny(RouteDeny::DirectRouteInsufficient)
    );

    let gate = RelayGate {
        scope: scoped_eu_policy(),
        candidates: vec![
            ResourceId(String::from("relay-us-unapproved")),
            ResourceId(String::from("relay-eu-1")),
            ResourceId(String::from("relay-eu-2")),
        ],
        evidence: vec![
            make_evidence("relay-us-unapproved", Plane::Transport, "us", NOW + 600),
            make_evidence("relay-eu-1", Plane::Transport, "eu", NOW + 600),
            make_evidence("relay-eu-2", Plane::Transport, "eu", NOW + 600),
        ],
        requirement: TransportRequirement::RelayOrDirect,
        verifier: Arc::new(TestVerifier {
            revoked_serial: Some(String::from("relay-eu-1-sn1")),
        }),
    };

    // Skips out-of-policy relay-us-unapproved and revoked relay-eu-1, selecting relay-eu-2.
    assert_eq!(
        gate.select_relay(NOW),
        Ok(ResourceId(String::from("relay-eu-2")))
    );
    assert_eq!(gate.admit_direct(), RouteDecision::Allow);

    // Unscoped relay gate selects the first candidate directly.
    let unscoped = RelayGate {
        scope: Scope::Unscoped,
        candidates: vec![ResourceId(String::from("relay-any"))],
        evidence: Vec::new(),
        requirement: TransportRequirement::RelayOrDirect,
        verifier: Arc::new(TestVerifier {
            revoked_serial: None,
        }),
    };
    assert_eq!(
        unscoped.select_relay(NOW),
        Ok(ResourceId(String::from("relay-any")))
    );
}

#[test]
fn metadata_gate_blocks_undeclared_sinks_across_all_kinds_and_allows_declared() {
    let undeclared = MetadataGate {
        scope: scoped_eu_policy(),
        destination: ResourceId(String::from("shadow-analytics")),
        evidence: vec![make_evidence(
            "shadow-analytics",
            Plane::Metadata,
            "eu",
            NOW + 600,
        )],
        verifier: Arc::new(TestVerifier {
            revoked_serial: None,
        }),
    };
    for kind in [
        MetadataKind::Discovery,
        MetadataKind::Telemetry,
        MetadataKind::Logs,
    ] {
        assert_eq!(
            undeclared.admit_egress(kind, NOW),
            RouteDecision::Deny(RouteDeny::MetadataDestinationNotDeclared)
        );
    }

    let declared = MetadataGate {
        scope: scoped_eu_policy(),
        destination: ResourceId(String::from("telemetry-eu")),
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
    for kind in [
        MetadataKind::Discovery,
        MetadataKind::Telemetry,
        MetadataKind::Logs,
    ] {
        assert_eq!(declared.admit_egress(kind, NOW), RouteDecision::Allow);
    }
}

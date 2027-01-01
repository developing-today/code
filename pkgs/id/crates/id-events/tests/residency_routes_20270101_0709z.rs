//! Integration tests for `id_events::residency_routes`
//! (Refs #3398, #5529).

use std::collections::BTreeSet;
use std::sync::Arc;

use id_core::residency::{
    Evidence, EvidenceVerifier, Jurisdiction, Plane, Policy, ResourceId, Scope,
};
use id_events::residency_routes::{
    CrossBoundaryConsent, FederationGate, MetadataGate, MetadataKind, RelayGate, RouteDecision,
    RouteDeny, TransportRequirement,
};

const NOW: u64 = 1_000_000;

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
        serial: format!("{resource}-serial-1"),
        signature: vec![1, 2, 3],
    }
}

fn eu_scoped_policy() -> Scope {
    let policy = Policy::new(["operator-ca".to_owned()])
        .allow(Plane::Storage, &["eu"], &["eu-store", "us-store"])
        .allow(Plane::Transport, &["eu"], &["relay-eu-1", "relay-eu-2"])
        .allow(Plane::Metadata, &["eu"], &["telemetry-eu"])
        .trust_evidence_source(Plane::Storage, "provider-control-plane")
        .trust_evidence_source(Plane::Transport, "provider-control-plane")
        .trust_evidence_source(Plane::Metadata, "provider-control-plane");
    Scope::Scoped(policy)
}

#[test]
fn federation_gate_enforces_non_empty_projection_and_cross_boundary_consent_disclosure() {
    let verifier = Arc::new(TestVerifier {
        revoked_serial: None,
    });
    let us_ev = make_evidence("us-store", Plane::Storage, "us", NOW + 3600);
    let mut projected = BTreeSet::new();
    projected.insert(ResourceId("world-alpha".to_owned()));

    // Empty projection is denied before evidence evaluation.
    let gate_no_consent = FederationGate {
        scope: eu_scoped_policy(),
        destination_store: ResourceId("us-store".to_owned()),
        destination_evidence: vec![us_ev.clone()],
        cross_boundary: None,
        verifier: verifier.clone(),
    };
    let empty_dec = gate_no_consent.admit_replication(&BTreeSet::new(), NOW);
    assert!(empty_dec.is_deny());
    assert_eq!(empty_dec.deny_reason(), Some(&RouteDeny::EmptyProjection));
    assert_eq!(RouteDeny::EmptyProjection.class(), "empty_projection");

    // Out-of-partition store without consent is denied.
    let no_consent_dec = gate_no_consent.admit_replication(&projected, NOW);
    assert_eq!(
        no_consent_dec,
        RouteDecision::Deny(RouteDeny::CrossBoundaryWithoutConsent)
    );

    // Consent present without disclosure is denied with CrossBoundaryNotDisclosed.
    let mut jurisdictions = BTreeSet::new();
    jurisdictions.insert(Jurisdiction("us".to_owned()));
    let mut resources = BTreeSet::new();
    resources.insert(ResourceId("us-store".to_owned()));
    let undisclosed = CrossBoundaryConsent {
        jurisdictions: jurisdictions.clone(),
        resources: resources.clone(),
        participant_consent: true,
        disclosed: false,
    };
    assert!(!undisclosed.is_complete());
    let gate_undisclosed = FederationGate {
        scope: eu_scoped_policy(),
        destination_store: ResourceId("us-store".to_owned()),
        destination_evidence: vec![us_ev.clone()],
        cross_boundary: Some(undisclosed),
        verifier: verifier.clone(),
    };
    assert_eq!(
        gate_undisclosed.admit_replication(&projected, NOW),
        RouteDecision::Deny(RouteDeny::CrossBoundaryNotDisclosed)
    );

    // Complete consent + disclosure admits the cross-boundary replica.
    let complete = CrossBoundaryConsent {
        jurisdictions,
        resources,
        participant_consent: true,
        disclosed: true,
    };
    assert!(complete.is_complete());
    let gate_ok = FederationGate {
        scope: eu_scoped_policy(),
        destination_store: ResourceId("us-store".to_owned()),
        destination_evidence: vec![us_ev],
        cross_boundary: Some(complete),
        verifier,
    };
    assert!(gate_ok.admit_replication(&projected, NOW).is_allow());
}

#[test]
fn relay_gate_skips_revoked_and_unapproved_relays_and_gates_direct_mode() {
    let verifier = Arc::new(TestVerifier {
        revoked_serial: Some("relay-eu-1-serial-1".to_owned()),
    });
    let gate = RelayGate {
        scope: eu_scoped_policy(),
        candidates: vec![
            ResourceId("relay-unapproved".to_owned()),
            ResourceId("relay-eu-1".to_owned()),
            ResourceId("relay-eu-2".to_owned()),
        ],
        evidence: vec![
            make_evidence("relay-eu-1", Plane::Transport, "eu", NOW + 3600),
            make_evidence("relay-eu-2", Plane::Transport, "eu", NOW + 3600),
        ],
        requirement: TransportRequirement::ManagedRouteProven,
        verifier: verifier.clone(),
    };

    // Unapproved and revoked relays are skipped; relay-eu-2 is selected.
    assert_eq!(
        gate.select_relay(NOW),
        Ok(ResourceId("relay-eu-2".to_owned()))
    );
    // ManagedRouteProven denies direct mode.
    assert_eq!(
        gate.admit_direct(),
        RouteDecision::Deny(RouteDeny::DirectRouteInsufficient)
    );
    assert_eq!(
        RouteDeny::DirectRouteInsufficient.class(),
        "direct_route_insufficient"
    );

    // Empty candidates returns NoRelayAvailable.
    let empty_gate = RelayGate {
        scope: eu_scoped_policy(),
        candidates: Vec::new(),
        evidence: Vec::new(),
        requirement: TransportRequirement::RelayOrDirect,
        verifier,
    };
    assert_eq!(
        empty_gate.select_relay(NOW),
        Err(RouteDeny::NoRelayAvailable)
    );
    assert!(empty_gate.admit_direct().is_allow());
}

#[test]
fn metadata_gate_denies_undeclared_sinks_and_admits_declared_evidenced_sink() {
    let verifier = Arc::new(TestVerifier {
        revoked_serial: None,
    });
    assert_eq!(MetadataKind::Discovery.as_str(), "discovery");
    assert_eq!(MetadataKind::Telemetry.as_str(), "telemetry");
    assert_eq!(MetadataKind::Logs.as_str(), "logs");

    let undeclared = MetadataGate {
        scope: eu_scoped_policy(),
        destination: ResourceId("external-logs".to_owned()),
        evidence: vec![make_evidence(
            "external-logs",
            Plane::Metadata,
            "eu",
            NOW + 3600,
        )],
        verifier: verifier.clone(),
    };
    assert_eq!(
        undeclared.admit_egress(MetadataKind::Logs, NOW),
        RouteDecision::Deny(RouteDeny::MetadataDestinationNotDeclared)
    );

    let declared = MetadataGate {
        scope: eu_scoped_policy(),
        destination: ResourceId("telemetry-eu".to_owned()),
        evidence: vec![make_evidence(
            "telemetry-eu",
            Plane::Metadata,
            "eu",
            NOW + 3600,
        )],
        verifier,
    };
    assert!(
        declared
            .admit_egress(MetadataKind::Telemetry, NOW)
            .is_allow()
    );
}

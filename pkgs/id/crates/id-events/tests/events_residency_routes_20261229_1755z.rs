//! Contract tests for `id_events::residency_routes` (`FederationGate`,
//! `RelayGate`, `MetadataGate`, `CrossBoundaryConsent`, and observability
//! denial-class labels) (`#5529`, `#3398`, `#4405`).

use std::collections::BTreeSet;
use std::sync::Arc;

use id_core::residency::{
    DenyReason, Evidence, EvidenceVerifier, Jurisdiction, Plane, Policy, ResourceId, Scope,
};
use id_events::residency_routes::{
    CrossBoundaryConsent, FederationGate, MetadataGate, MetadataKind, RelayGate, RouteDecision,
    RouteDeny, TransportRequirement,
};

const NOW: u64 = 2_000_000;

#[derive(Debug)]
struct StaticVerifier {
    revoked_serial: Option<String>,
    valid_sig: bool,
}

impl EvidenceVerifier for StaticVerifier {
    fn signature_valid(&self, _evidence: &Evidence) -> bool {
        self.valid_sig
    }

    fn revoked(&self, evidence: &Evidence) -> bool {
        self.revoked_serial.as_deref() == Some(evidence.serial.as_str())
    }
}

fn make_evidence(resource: &str, plane: Plane, jurisdiction: &str, expires_at: u64) -> Evidence {
    Evidence {
        issuer: "fleet-ca".to_owned(),
        resource: ResourceId(resource.to_owned()),
        plane,
        jurisdiction: Jurisdiction(jurisdiction.to_owned()),
        source: "fleet-inventory".to_owned(),
        expires_at,
        serial: format!("{resource}-serial"),
        signature: vec![0xA5],
    }
}

fn eu_scope() -> Scope {
    let policy = Policy::new(["fleet-ca".to_owned()])
        .allow(
            Plane::Storage,
            &["eu"],
            &["eu-primary", "eu-replica", "us-replica"],
        )
        .allow(Plane::Transport, &["eu"], &["relay-eu-1", "relay-eu-2"])
        .allow(Plane::Metadata, &["eu"], &["otel-eu", "logs-eu"])
        .trust_evidence_source(Plane::Storage, "fleet-inventory")
        .trust_evidence_source(Plane::Transport, "fleet-inventory")
        .trust_evidence_source(Plane::Metadata, "fleet-inventory");
    Scope::Scoped(policy)
}

fn sample_projection() -> BTreeSet<ResourceId> {
    [ResourceId("world-state".to_owned())].into_iter().collect()
}

#[test]
fn route_deny_classes_metadata_labels_and_consent_completeness_are_stable() {
    assert_eq!(RouteDeny::Residency(Vec::new()).class(), "residency");
    assert_eq!(RouteDeny::EmptyProjection.class(), "empty_projection");
    assert_eq!(
        RouteDeny::CrossBoundaryWithoutConsent.class(),
        "cross_boundary_without_consent"
    );
    assert_eq!(
        RouteDeny::CrossBoundaryNotDisclosed.class(),
        "cross_boundary_not_disclosed"
    );
    assert_eq!(RouteDeny::NoRelayAvailable.class(), "no_relay_available");
    assert_eq!(RouteDeny::NoApprovedRelay.class(), "no_approved_relay");
    assert_eq!(
        RouteDeny::DirectRouteInsufficient.class(),
        "direct_route_insufficient"
    );
    assert_eq!(
        RouteDeny::MetadataDestinationNotDeclared.class(),
        "metadata_destination_not_declared"
    );

    assert_eq!(MetadataKind::Discovery.as_str(), "discovery");
    assert_eq!(MetadataKind::Telemetry.as_str(), "telemetry");
    assert_eq!(MetadataKind::Logs.as_str(), "logs");

    assert!(RouteDecision::Allow.is_allow());
    assert!(!RouteDecision::Allow.is_deny());
    assert_eq!(RouteDecision::Allow.deny_reason(), None);

    let denied = RouteDecision::Deny(RouteDeny::NoApprovedRelay);
    assert!(!denied.is_allow());
    assert!(denied.is_deny());
    assert_eq!(denied.deny_reason(), Some(&RouteDeny::NoApprovedRelay));

    let missing_disclosure = CrossBoundaryConsent {
        jurisdictions: [Jurisdiction("us".to_owned())].into_iter().collect(),
        resources: [ResourceId("us-replica".to_owned())].into_iter().collect(),
        participant_consent: true,
        disclosed: false,
    };
    assert!(!missing_disclosure.is_complete());

    let missing_consent = CrossBoundaryConsent {
        participant_consent: false,
        disclosed: true,
        ..missing_disclosure.clone()
    };
    assert!(!missing_consent.is_complete());

    let complete = CrossBoundaryConsent {
        participant_consent: true,
        disclosed: true,
        ..missing_disclosure
    };
    assert!(complete.is_complete());
}

#[test]
fn federation_gate_enforces_partition_consent_disclosure_and_verifier_status() {
    let verifier = Arc::new(StaticVerifier {
        revoked_serial: None,
        valid_sig: true,
    });

    // Unscoped disables the gate even for empty projections.
    let unscoped = FederationGate {
        scope: Scope::Unscoped,
        destination_store: ResourceId("any-store".to_owned()),
        destination_evidence: Vec::new(),
        cross_boundary: None,
        verifier: Arc::clone(&verifier) as Arc<dyn EvidenceVerifier + Send + Sync>,
    };
    assert!(unscoped.admit_replication(&BTreeSet::new(), NOW).is_allow());

    // Scoped empty projection is rejected.
    let in_partition = FederationGate {
        scope: eu_scope(),
        destination_store: ResourceId("eu-replica".to_owned()),
        destination_evidence: vec![make_evidence("eu-replica", Plane::Storage, "eu", NOW + 600)],
        cross_boundary: None,
        verifier: Arc::clone(&verifier) as Arc<dyn EvidenceVerifier + Send + Sync>,
    };
    assert_eq!(
        in_partition.admit_replication(&BTreeSet::new(), NOW),
        RouteDecision::Deny(RouteDeny::EmptyProjection)
    );
    assert!(
        in_partition
            .admit_replication(&sample_projection(), NOW)
            .is_allow()
    );

    // Cross-boundary requires both participant_consent and disclosed, naming the destination.
    let mut cross = FederationGate {
        scope: eu_scope(),
        destination_store: ResourceId("us-replica".to_owned()),
        destination_evidence: vec![make_evidence("us-replica", Plane::Storage, "us", NOW + 600)],
        cross_boundary: None,
        verifier: Arc::clone(&verifier) as Arc<dyn EvidenceVerifier + Send + Sync>,
    };
    assert_eq!(
        cross.admit_replication(&sample_projection(), NOW),
        RouteDecision::Deny(RouteDeny::CrossBoundaryWithoutConsent)
    );

    cross.cross_boundary = Some(CrossBoundaryConsent {
        jurisdictions: [Jurisdiction("us".to_owned())].into_iter().collect(),
        resources: [ResourceId("us-replica".to_owned())].into_iter().collect(),
        participant_consent: false,
        disclosed: true,
    });
    assert_eq!(
        cross.admit_replication(&sample_projection(), NOW),
        RouteDecision::Deny(RouteDeny::CrossBoundaryNotDisclosed)
    );

    cross.cross_boundary = Some(CrossBoundaryConsent {
        jurisdictions: [Jurisdiction("us".to_owned())].into_iter().collect(),
        resources: [ResourceId("us-replica".to_owned())].into_iter().collect(),
        participant_consent: true,
        disclosed: true,
    });
    assert!(
        cross
            .admit_replication(&sample_projection(), NOW)
            .is_allow()
    );

    // Revoked evidence still denies even with complete cross-boundary consent.
    cross.verifier = Arc::new(StaticVerifier {
        revoked_serial: Some("us-replica-serial".to_owned()),
        valid_sig: true,
    });
    let revoked_decision = cross.admit_replication(&sample_projection(), NOW);
    assert!(matches!(
        revoked_decision,
        RouteDecision::Deny(RouteDeny::Residency(ref reasons))
            if reasons.contains(&DenyReason::Revoked(Plane::Storage))
    ));
}

#[test]
fn relay_gate_skips_unapproved_or_expired_candidates_and_gates_direct_mode() {
    let verifier = Arc::new(StaticVerifier {
        revoked_serial: Some("relay-eu-1-serial".to_owned()),
        valid_sig: true,
    });

    // Empty candidates report NoRelayAvailable even when unscoped.
    let empty_gate = RelayGate {
        scope: Scope::Unscoped,
        candidates: Vec::new(),
        evidence: Vec::new(),
        requirement: TransportRequirement::RelayOrDirect,
        verifier: Arc::clone(&verifier) as Arc<dyn EvidenceVerifier + Send + Sync>,
    };
    assert_eq!(
        empty_gate.select_relay(NOW),
        Err(RouteDeny::NoRelayAvailable)
    );

    // Unscoped picks the first candidate in preference order.
    let unscoped_gate = RelayGate {
        scope: Scope::Unscoped,
        candidates: vec![
            ResourceId("relay-any".to_owned()),
            ResourceId("relay-eu-2".to_owned()),
        ],
        evidence: Vec::new(),
        requirement: TransportRequirement::RelayOrDirect,
        verifier: Arc::clone(&verifier) as Arc<dyn EvidenceVerifier + Send + Sync>,
    };
    assert_eq!(
        unscoped_gate.select_relay(NOW),
        Ok(ResourceId("relay-any".to_owned()))
    );

    // Scoped skips revoked relay-eu-1 and out-of-policy relay-us, picking relay-eu-2.
    let scoped_gate = RelayGate {
        scope: eu_scope(),
        candidates: vec![
            ResourceId("relay-eu-1".to_owned()),
            ResourceId("relay-us".to_owned()),
            ResourceId("relay-eu-2".to_owned()),
        ],
        evidence: vec![
            make_evidence("relay-eu-1", Plane::Transport, "eu", NOW + 600),
            make_evidence("relay-us", Plane::Transport, "us", NOW + 600),
            make_evidence("relay-eu-2", Plane::Transport, "eu", NOW + 600),
        ],
        requirement: TransportRequirement::ManagedRouteProven,
        verifier,
    };
    assert_eq!(
        scoped_gate.select_relay(NOW),
        Ok(ResourceId("relay-eu-2".to_owned()))
    );
    assert_eq!(
        scoped_gate.admit_direct(),
        RouteDecision::Deny(RouteDeny::DirectRouteInsufficient)
    );
}

#[test]
fn metadata_gate_enforces_declared_destinations_and_fresh_evidence_for_all_kinds() {
    let verifier = Arc::new(StaticVerifier {
        revoked_serial: None,
        valid_sig: true,
    });

    let declared_ok = MetadataGate {
        scope: eu_scope(),
        destination: ResourceId("otel-eu".to_owned()),
        evidence: vec![make_evidence("otel-eu", Plane::Metadata, "eu", NOW + 600)],
        verifier: Arc::clone(&verifier) as Arc<dyn EvidenceVerifier + Send + Sync>,
    };
    for kind in [
        MetadataKind::Discovery,
        MetadataKind::Telemetry,
        MetadataKind::Logs,
    ] {
        assert!(declared_ok.admit_egress(kind, NOW).is_allow());
    }

    let undeclared = MetadataGate {
        scope: eu_scope(),
        destination: ResourceId("otel-us".to_owned()),
        evidence: vec![make_evidence("otel-us", Plane::Metadata, "eu", NOW + 600)],
        verifier: Arc::clone(&verifier) as Arc<dyn EvidenceVerifier + Send + Sync>,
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

    let expired = MetadataGate {
        scope: eu_scope(),
        destination: ResourceId("logs-eu".to_owned()),
        evidence: vec![make_evidence("logs-eu", Plane::Metadata, "eu", NOW - 1)],
        verifier,
    };
    let decision = expired.admit_egress(MetadataKind::Logs, NOW);
    assert!(matches!(
        decision,
        RouteDecision::Deny(RouteDeny::Residency(ref reasons))
            if reasons.contains(&DenyReason::Expired(Plane::Metadata))
    ));
}

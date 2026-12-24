#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs
)]

use id_core::residency::{Evidence, EvidenceVerifier, Plane, Policy, ResourceId, Scope};
use id_events::residency_routes::{
    FederationGate, MetadataGate, MetadataKind, RelayGate, RouteDecision, RouteDeny,
    TransportRequirement,
};
use std::collections::BTreeSet;
use std::sync::Arc;

struct AlwaysValidVerifier;

impl EvidenceVerifier for AlwaysValidVerifier {
    fn signature_valid(&self, _evidence: &Evidence) -> bool {
        true
    }

    fn revoked(&self, _evidence: &Evidence) -> bool {
        false
    }
}

#[test]
fn federation_gate_denies_empty_projection_and_allows_unscoped_non_empty() {
    let gate = FederationGate {
        scope: Scope::Unscoped,
        destination_store: ResourceId("store-eu-1".to_owned()),
        destination_evidence: Vec::new(),
        cross_boundary: None,
        verifier: Arc::new(AlwaysValidVerifier),
    };

    // The empty-projection denial applies to a scoped gate: an unscoped
    // gate is disabled entirely (Scope::Unscoped "disables the gate",
    // residency_routes.rs FederationGate::scope). The scoped gate denies
    // the empty projection before any evidence evaluation.
    let scoped_gate = FederationGate {
        scope: Scope::Scoped(
            Policy::new(["operator-ca".to_owned()])
                .allow(Plane::Storage, &["eu"], &["store-eu-1"]),
        ),
        destination_store: ResourceId("store-eu-1".to_owned()),
        destination_evidence: Vec::new(),
        cross_boundary: None,
        verifier: Arc::new(AlwaysValidVerifier),
    };
    let empty = BTreeSet::new();
    assert_eq!(
        scoped_gate.admit_replication(&empty, 1_000),
        RouteDecision::Deny(RouteDeny::EmptyProjection)
    );

    let mut projected = BTreeSet::new();
    projected.insert(ResourceId("store-local".to_owned()));
    assert!(gate.admit_replication(&projected, 1_000).is_allow());
}

#[test]
fn relay_gate_direct_and_empty_candidates_contract() {
    let gate = RelayGate {
        scope: Scope::Unscoped,
        candidates: Vec::new(),
        evidence: Vec::new(),
        requirement: TransportRequirement::RelayOrDirect,
        verifier: Arc::new(AlwaysValidVerifier),
    };
    assert!(gate.admit_direct().is_allow());
    assert_eq!(gate.select_relay(1_000), Err(RouteDeny::NoRelayAvailable));

    let managed = RelayGate {
        requirement: TransportRequirement::ManagedRouteProven,
        ..gate
    };
    assert_eq!(
        managed.admit_direct(),
        RouteDecision::Deny(RouteDeny::DirectRouteInsufficient)
    );
}

#[test]
fn metadata_gate_allows_unscoped_egress_across_kinds() {
    let gate = MetadataGate {
        scope: Scope::Unscoped,
        destination: ResourceId("metrics-1".to_owned()),
        evidence: Vec::new(),
        verifier: Arc::new(AlwaysValidVerifier),
    };
    assert!(gate.admit_egress(MetadataKind::Discovery, 1_000).is_allow());
    assert!(gate.admit_egress(MetadataKind::Telemetry, 1_000).is_allow());
    assert!(gate.admit_egress(MetadataKind::Logs, 1_000).is_allow());
}

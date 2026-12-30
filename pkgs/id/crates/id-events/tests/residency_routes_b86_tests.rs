#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;
use std::sync::Arc;

use id_core::residency::{
    Evidence, EvidenceVerifier, Jurisdiction, Plane, Policy, ResourceId, Scope,
};
use id_events::residency_routes::{
    FederationGate, RelayGate, RouteDecision, RouteDeny, TransportRequirement,
};

struct AllowAllVerifier;

impl EvidenceVerifier for AllowAllVerifier {
    fn signature_valid(&self, _evidence: &Evidence) -> bool {
        true
    }

    fn revoked(&self, _evidence: &Evidence) -> bool {
        false
    }
}

fn eu_evidence(resource: &str, plane: Plane) -> Evidence {
    Evidence {
        issuer: "ca".to_owned(),
        resource: ResourceId(resource.to_owned()),
        plane,
        jurisdiction: Jurisdiction("eu".to_owned()),
        source: "control-plane".to_owned(),
        expires_at: 2_000_000,
        serial: format!("{resource}-s1"),
        signature: vec![1],
    }
}

#[test]
fn relay_gate_selects_approved_relay_and_enforces_direct_requirement() {
    let policy = Policy::new(["ca".to_owned()])
        .allow(Plane::Transport, &["eu"], &["relay-eu"])
        .trust_evidence_source(Plane::Transport, "control-plane");

    let gate = RelayGate {
        scope: Scope::Scoped(policy),
        candidates: vec![
            ResourceId("relay-us".to_owned()),
            ResourceId("relay-eu".to_owned()),
        ],
        evidence: vec![eu_evidence("relay-eu", Plane::Transport)],
        requirement: TransportRequirement::ManagedRouteProven,
        verifier: Arc::new(AllowAllVerifier),
    };

    assert_eq!(
        gate.select_relay(1_000_000).expect("selects eu relay"),
        ResourceId("relay-eu".to_owned())
    );
    assert_eq!(
        gate.admit_direct(),
        RouteDecision::Deny(RouteDeny::DirectRouteInsufficient)
    );
}

#[test]
fn relay_gate_handles_empty_candidates_and_unscoped_direct_route() {
    let gate = RelayGate {
        scope: Scope::Unscoped,
        candidates: Vec::new(),
        evidence: Vec::new(),
        requirement: TransportRequirement::RelayOrDirect,
        verifier: Arc::new(AllowAllVerifier),
    };
    assert_eq!(
        gate.select_relay(1_000_000),
        Err(RouteDeny::NoRelayAvailable)
    );
    assert!(gate.admit_direct().is_allow());
}

#[test]
fn federation_gate_rejects_empty_projection_under_scoped_policy() {
    let policy = Policy::new(["ca".to_owned()])
        .allow(Plane::Storage, &["eu"], &["dest-eu"])
        .trust_evidence_source(Plane::Storage, "control-plane");

    let gate = FederationGate {
        scope: Scope::Scoped(policy),
        destination_store: ResourceId("dest-eu".to_owned()),
        destination_evidence: vec![eu_evidence("dest-eu", Plane::Storage)],
        cross_boundary: None,
        verifier: Arc::new(AllowAllVerifier),
    };

    let empty = BTreeSet::new();
    assert_eq!(
        gate.admit_replication(&empty, 1_000_000),
        RouteDecision::Deny(RouteDeny::EmptyProjection)
    );

    let mut non_empty = BTreeSet::new();
    non_empty.insert(ResourceId("doc-1".to_owned()));
    assert!(gate.admit_replication(&non_empty, 1_000_000).is_allow());
}

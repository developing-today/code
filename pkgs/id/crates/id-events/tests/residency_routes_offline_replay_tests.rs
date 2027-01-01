//! Offline-replay verification tests for [`id_events::residency_routes`]
//! (Refs #5529, #3398).
//!
//! These tests exercise deterministic offline policy replay across
//! [`FederationGate`], [`RelayGate`], and [`MetadataGate`], covering
//! cross-boundary consent & disclosure, revocation/signature rejection,
//! preference-order relay selection, metadata-kind parity, and
//! evidence-shadowing / unscoped-direct edge cases without network or disk I/O.

use std::collections::BTreeSet;
use std::sync::Arc;

use id_core::residency::{
    Evidence, EvidenceVerifier, Jurisdiction, Plane, Policy, ResourceId, Scope,
};
use id_events::residency_routes::{
    CrossBoundaryConsent, FederationGate, MetadataGate, MetadataKind, RelayGate, RouteDecision,
    RouteDeny, TransportRequirement,
};

const NOW: u64 = 1_800_000_000;

#[derive(Debug)]
struct ReplayVerifier {
    revoked_serial: Option<String>,
    valid_signatures: bool,
}

impl EvidenceVerifier for ReplayVerifier {
    fn signature_valid(&self, _evidence: &Evidence) -> bool {
        self.valid_signatures
    }

    fn revoked(&self, evidence: &Evidence) -> bool {
        self.revoked_serial.as_deref() == Some(evidence.serial.as_str())
    }
}

fn ok_verifier() -> Arc<dyn EvidenceVerifier + Send + Sync> {
    Arc::new(ReplayVerifier {
        revoked_serial: None,
        valid_signatures: true,
    })
}

fn make_evidence(
    resource: &str,
    plane: Plane,
    jurisdiction: &str,
    expires_at: u64,
    serial: &str,
) -> Evidence {
    Evidence {
        issuer: "operator-ca".to_owned(),
        resource: ResourceId(resource.to_owned()),
        plane,
        jurisdiction: Jurisdiction(jurisdiction.to_owned()),
        source: "provider-control-plane".to_owned(),
        expires_at,
        serial: serial.to_owned(),
        signature: vec![1, 2, 3],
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

fn sample_projection() -> BTreeSet<ResourceId> {
    [ResourceId("world-docs".to_owned())].into_iter().collect()
}

#[test]
fn federation_replay_is_deterministic_and_denies_empty_projection_under_scope() {
    let unscoped = FederationGate {
        scope: Scope::Unscoped,
        destination_store: ResourceId("anywhere".to_owned()),
        destination_evidence: Vec::new(),
        cross_boundary: None,
        verifier: ok_verifier(),
    };
    assert!(unscoped.admit_replication(&BTreeSet::new(), NOW).is_allow());

    let scoped = FederationGate {
        scope: eu_scope(),
        destination_store: ResourceId("peer-eu-store".to_owned()),
        destination_evidence: vec![make_evidence(
            "peer-eu-store",
            Plane::Storage,
            "eu",
            NOW + 3_600,
            "s-1",
        )],
        cross_boundary: None,
        verifier: ok_verifier(),
    };
    let empty_decision = scoped.admit_replication(&BTreeSet::new(), NOW);
    assert_eq!(
        empty_decision,
        RouteDecision::Deny(RouteDeny::EmptyProjection)
    );
    assert!(empty_decision.is_deny());
    assert_eq!(
        empty_decision.deny_reason().map(RouteDeny::class),
        Some("empty_projection")
    );

    let d1 = scoped.admit_replication(&sample_projection(), NOW);
    let d2 = scoped.admit_replication(&sample_projection(), NOW);
    assert_eq!(d1, RouteDecision::Allow);
    assert_eq!(d1, d2);
}

#[test]
fn federation_cross_boundary_requires_consent_disclosure_and_exact_target_match() {
    let mut gate = FederationGate {
        scope: eu_scope(),
        destination_store: ResourceId("us-store".to_owned()),
        destination_evidence: vec![make_evidence(
            "us-store",
            Plane::Storage,
            "us",
            NOW + 3_600,
            "us-1",
        )],
        cross_boundary: None,
        verifier: ok_verifier(),
    };

    assert_eq!(
        gate.admit_replication(&sample_projection(), NOW),
        RouteDecision::Deny(RouteDeny::CrossBoundaryWithoutConsent)
    );

    let partial = CrossBoundaryConsent {
        jurisdictions: [Jurisdiction("us".to_owned())].into_iter().collect(),
        resources: [ResourceId("us-store".to_owned())].into_iter().collect(),
        participant_consent: true,
        disclosed: false,
    };
    assert!(!partial.is_complete());
    gate.cross_boundary = Some(partial);
    assert_eq!(
        gate.admit_replication(&sample_projection(), NOW),
        RouteDecision::Deny(RouteDeny::CrossBoundaryNotDisclosed)
    );

    let wrong_resource = CrossBoundaryConsent {
        jurisdictions: [Jurisdiction("us".to_owned())].into_iter().collect(),
        resources: [ResourceId("other-store".to_owned())].into_iter().collect(),
        participant_consent: true,
        disclosed: true,
    };
    assert!(wrong_resource.is_complete());
    gate.cross_boundary = Some(wrong_resource);
    assert_eq!(
        gate.admit_replication(&sample_projection(), NOW),
        RouteDecision::Deny(RouteDeny::CrossBoundaryWithoutConsent)
    );

    let valid = CrossBoundaryConsent {
        jurisdictions: [Jurisdiction("us".to_owned())].into_iter().collect(),
        resources: [ResourceId("us-store".to_owned())].into_iter().collect(),
        participant_consent: true,
        disclosed: true,
    };
    assert!(valid.is_complete());
    gate.cross_boundary = Some(valid);
    assert_eq!(
        gate.admit_replication(&sample_projection(), NOW),
        RouteDecision::Allow
    );
}

#[test]
fn federation_first_match_evidence_shadowing_locks_current_find_semantics() {
    let expired = make_evidence("peer-eu-store", Plane::Storage, "eu", NOW - 1, "old");
    let fresh = make_evidence("peer-eu-store", Plane::Storage, "eu", NOW + 3_600, "new");

    // Current implementation uses `.iter().find(...)`: an expired record before a
    // fresh renewal for the same (plane, resource) shadows the renewal and denies.
    let expired_first = FederationGate {
        scope: eu_scope(),
        destination_store: ResourceId("peer-eu-store".to_owned()),
        destination_evidence: vec![expired.clone(), fresh.clone()],
        cross_boundary: None,
        verifier: ok_verifier(),
    };
    assert!(matches!(
        expired_first.admit_replication(&sample_projection(), NOW),
        RouteDecision::Deny(RouteDeny::Residency(_))
    ));

    let fresh_first = FederationGate {
        scope: eu_scope(),
        destination_store: ResourceId("peer-eu-store".to_owned()),
        destination_evidence: vec![fresh, expired],
        cross_boundary: None,
        verifier: ok_verifier(),
    };
    assert_eq!(
        fresh_first.admit_replication(&sample_projection(), NOW),
        RouteDecision::Allow
    );
}

#[test]
fn federation_revoked_and_invalid_signature_evidence_are_denied() {
    let ev = make_evidence("peer-eu-store", Plane::Storage, "eu", NOW + 3_600, "rev-9");

    let revoked_gate = FederationGate {
        scope: eu_scope(),
        destination_store: ResourceId("peer-eu-store".to_owned()),
        destination_evidence: vec![ev.clone()],
        cross_boundary: None,
        verifier: Arc::new(ReplayVerifier {
            revoked_serial: Some("rev-9".to_owned()),
            valid_signatures: true,
        }),
    };
    assert!(matches!(
        revoked_gate.admit_replication(&sample_projection(), NOW),
        RouteDecision::Deny(RouteDeny::Residency(_))
    ));

    let bad_sig_gate = FederationGate {
        scope: eu_scope(),
        destination_store: ResourceId("peer-eu-store".to_owned()),
        destination_evidence: vec![ev],
        cross_boundary: None,
        verifier: Arc::new(ReplayVerifier {
            revoked_serial: None,
            valid_signatures: false,
        }),
    };
    assert!(matches!(
        bad_sig_gate.admit_replication(&sample_projection(), NOW),
        RouteDecision::Deny(RouteDeny::Residency(_))
    ));
}

#[test]
fn relay_selection_skips_unapproved_expired_revoked_and_preserves_preference_order() {
    let empty_gate = RelayGate {
        scope: eu_scope(),
        candidates: Vec::new(),
        evidence: Vec::new(),
        requirement: TransportRequirement::RelayOrDirect,
        verifier: ok_verifier(),
    };
    assert_eq!(
        empty_gate.select_relay(NOW),
        Err(RouteDeny::NoRelayAvailable)
    );

    let unscoped = RelayGate {
        scope: Scope::Unscoped,
        candidates: vec![
            ResourceId("relay-any-1".to_owned()),
            ResourceId("relay-any-2".to_owned()),
        ],
        evidence: Vec::new(),
        requirement: TransportRequirement::RelayOrDirect,
        verifier: ok_verifier(),
    };
    assert_eq!(
        unscoped.select_relay(NOW),
        Ok(ResourceId("relay-any-1".to_owned()))
    );

    let scoped = RelayGate {
        scope: eu_scope(),
        candidates: vec![
            ResourceId("relay-unknown".to_owned()),
            ResourceId("relay-eu-1".to_owned()),
            ResourceId("relay-eu-2".to_owned()),
        ],
        evidence: vec![
            make_evidence("relay-eu-1", Plane::Transport, "eu", NOW + 3_600, "rev-r1"),
            make_evidence("relay-eu-2", Plane::Transport, "eu", NOW + 3_600, "ok-r2"),
        ],
        requirement: TransportRequirement::RelayOrDirect,
        verifier: Arc::new(ReplayVerifier {
            revoked_serial: Some("rev-r1".to_owned()),
            valid_signatures: true,
        }),
    };
    assert_eq!(
        scoped.select_relay(NOW),
        Ok(ResourceId("relay-eu-2".to_owned()))
    );

    let none_approved = RelayGate {
        scope: eu_scope(),
        candidates: vec![ResourceId("relay-eu-1".to_owned())],
        evidence: vec![make_evidence(
            "relay-eu-1",
            Plane::Transport,
            "eu",
            NOW - 10,
            "exp-r1",
        )],
        requirement: TransportRequirement::RelayOrDirect,
        verifier: ok_verifier(),
    };
    assert_eq!(
        none_approved.select_relay(NOW),
        Err(RouteDeny::NoApprovedRelay)
    );
}

#[test]
fn relay_admit_direct_locks_current_unscoped_managed_route_behavior() {
    let allow_direct = RelayGate {
        scope: eu_scope(),
        candidates: Vec::new(),
        evidence: Vec::new(),
        requirement: TransportRequirement::RelayOrDirect,
        verifier: ok_verifier(),
    };
    assert_eq!(allow_direct.admit_direct(), RouteDecision::Allow);

    // Current implementation checks only `self.requirement` and does not inspect
    // `self.scope`, so `Scope::Unscoped` with `ManagedRouteProven` still denies direct.
    let unscoped_managed = RelayGate {
        scope: Scope::Unscoped,
        candidates: Vec::new(),
        evidence: Vec::new(),
        requirement: TransportRequirement::ManagedRouteProven,
        verifier: ok_verifier(),
    };
    assert_eq!(
        unscoped_managed.admit_direct(),
        RouteDecision::Deny(RouteDeny::DirectRouteInsufficient)
    );
    assert_eq!(
        RouteDeny::DirectRouteInsufficient.class(),
        "direct_route_insufficient"
    );
}

#[test]
fn relay_select_relay_does_not_block_on_managed_route_proven_requirement() {
    let gate = RelayGate {
        scope: eu_scope(),
        candidates: vec![ResourceId("relay-eu-1".to_owned())],
        evidence: vec![make_evidence(
            "relay-eu-1",
            Plane::Transport,
            "eu",
            NOW + 3_600,
            "r-1",
        )],
        requirement: TransportRequirement::ManagedRouteProven,
        verifier: ok_verifier(),
    };
    assert_eq!(
        gate.select_relay(NOW),
        Ok(ResourceId("relay-eu-1".to_owned()))
    );
    assert_eq!(
        gate.admit_direct(),
        RouteDecision::Deny(RouteDeny::DirectRouteInsufficient)
    );
}

#[test]
fn metadata_gate_blocks_undeclared_destinations_across_all_kinds() {
    assert_eq!(MetadataKind::Discovery.as_str(), "discovery");
    assert_eq!(MetadataKind::Telemetry.as_str(), "telemetry");
    assert_eq!(MetadataKind::Logs.as_str(), "logs");

    // Even an approved transport relay is denied as a metadata destination unless declared.
    let undeclared = MetadataGate {
        scope: eu_scope(),
        destination: ResourceId("relay-eu-1".to_owned()),
        evidence: vec![make_evidence(
            "relay-eu-1",
            Plane::Metadata,
            "eu",
            NOW + 3_600,
            "m-relay",
        )],
        verifier: ok_verifier(),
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
        scope: eu_scope(),
        destination: ResourceId("telemetry-eu".to_owned()),
        evidence: vec![make_evidence(
            "telemetry-eu",
            Plane::Metadata,
            "eu",
            NOW + 3_600,
            "m-eu",
        )],
        verifier: ok_verifier(),
    };
    for kind in [
        MetadataKind::Discovery,
        MetadataKind::Telemetry,
        MetadataKind::Logs,
    ] {
        assert_eq!(declared.admit_egress(kind, NOW), RouteDecision::Allow);
    }
}

#[test]
fn metadata_and_relay_first_match_evidence_shadowing_is_order_sensitive() {
    let stale_meta = make_evidence("telemetry-eu", Plane::Metadata, "eu", NOW - 1, "m-old");
    let fresh_meta = make_evidence("telemetry-eu", Plane::Metadata, "eu", NOW + 3_600, "m-new");

    let meta_stale_first = MetadataGate {
        scope: eu_scope(),
        destination: ResourceId("telemetry-eu".to_owned()),
        evidence: vec![stale_meta.clone(), fresh_meta.clone()],
        verifier: ok_verifier(),
    };
    assert!(matches!(
        meta_stale_first.admit_egress(MetadataKind::Telemetry, NOW),
        RouteDecision::Deny(RouteDeny::Residency(_))
    ));

    let meta_fresh_first = MetadataGate {
        scope: eu_scope(),
        destination: ResourceId("telemetry-eu".to_owned()),
        evidence: vec![fresh_meta, stale_meta],
        verifier: ok_verifier(),
    };
    assert_eq!(
        meta_fresh_first.admit_egress(MetadataKind::Telemetry, NOW),
        RouteDecision::Allow
    );

    let stale_relay = make_evidence("relay-eu-1", Plane::Transport, "eu", NOW - 1, "r-old");
    let fresh_relay = make_evidence("relay-eu-1", Plane::Transport, "eu", NOW + 3_600, "r-new");

    let relay_stale_first = RelayGate {
        scope: eu_scope(),
        candidates: vec![ResourceId("relay-eu-1".to_owned())],
        evidence: vec![stale_relay.clone(), fresh_relay.clone()],
        requirement: TransportRequirement::RelayOrDirect,
        verifier: ok_verifier(),
    };
    assert_eq!(
        relay_stale_first.select_relay(NOW),
        Err(RouteDeny::NoApprovedRelay)
    );

    let relay_fresh_first = RelayGate {
        scope: eu_scope(),
        candidates: vec![ResourceId("relay-eu-1".to_owned())],
        evidence: vec![fresh_relay, stale_relay],
        requirement: TransportRequirement::RelayOrDirect,
        verifier: ok_verifier(),
    };
    assert_eq!(
        relay_fresh_first.select_relay(NOW),
        Ok(ResourceId("relay-eu-1".to_owned()))
    );
}

//! Integration regression tests for `id_core::boundary_surfaces` (Refs #7787).

use std::collections::BTreeSet;

use id_core::boundary::{AssuranceLevel as BoundaryAssurance, EnforcementPoint};
use id_core::boundary_surfaces::{
    FrameworkOutcome, Surface, assurance_to_boundary, assurance_to_residency, is_trusted_peer,
    peer_asserted_claim,
};
use id_core::residency::{
    AssuranceLevel as ResidencyAssurance, Evidence, Jurisdiction, Plane, PrivacyClass, ResourceId,
    SubjectEvidence,
};

fn sample_claim(assurance: ResidencyAssurance) -> SubjectEvidence {
    SubjectEvidence {
        subject: String::from("user-2223z"),
        assurance,
        basis: String::from("attestation-ref-1"),
        privacy_class: PrivacyClass::Derived,
        placement_evidence: Evidence {
            issuer: String::from("peer-issuer"),
            resource: ResourceId(String::from("res-blob-1")),
            plane: Plane::Storage,
            jurisdiction: Jurisdiction(String::from("US")),
            source: String::from("provider-control-plane"),
            expires_at: 2_000_000_000,
            serial: String::from("ser-001"),
            signature: vec![1, 2, 3, 4],
        },
    }
}

#[test]
fn surface_names_enforcement_points_and_hop_planes_match_scope_table() {
    assert_eq!(Surface::SignupLogin.name(), "signup_login");
    assert_eq!(
        Surface::SignupLogin.enforcement_points(),
        &[EnforcementPoint::AccountCreation, EnforcementPoint::Login]
    );
    assert_eq!(
        Surface::SignupLogin.hop_planes(),
        &[Plane::Transport, Plane::Storage]
    );

    assert_eq!(
        Surface::WorldMembershipBlobs.name(),
        "world_membership_blobs"
    );
    assert_eq!(
        Surface::WorldMembershipBlobs.enforcement_points(),
        &[
            EnforcementPoint::WorldMembership,
            EnforcementPoint::BlobStorage
        ]
    );
    assert_eq!(
        Surface::WorldMembershipBlobs.hop_planes(),
        &[Plane::Storage, Plane::Processing]
    );

    assert_eq!(
        Surface::BridgeFederationRelay.name(),
        "bridge_federation_relay"
    );
    assert_eq!(
        Surface::BridgeFederationRelay.enforcement_points(),
        &[
            EnforcementPoint::BridgeFederation,
            EnforcementPoint::RelayTransit
        ]
    );
    assert_eq!(
        Surface::BridgeFederationRelay.hop_planes(),
        &[Plane::Transport]
    );

    assert_eq!(
        Surface::for_point(EnforcementPoint::AccountCreation),
        Some(Surface::SignupLogin)
    );
    assert_eq!(
        Surface::for_point(EnforcementPoint::Login),
        Some(Surface::SignupLogin)
    );
    assert_eq!(
        Surface::for_point(EnforcementPoint::WorldMembership),
        Some(Surface::WorldMembershipBlobs)
    );
    assert_eq!(
        Surface::for_point(EnforcementPoint::BlobStorage),
        Some(Surface::WorldMembershipBlobs)
    );
    assert_eq!(
        Surface::for_point(EnforcementPoint::BridgeFederation),
        Some(Surface::BridgeFederationRelay)
    );
    assert_eq!(
        Surface::for_point(EnforcementPoint::RelayTransit),
        Some(Surface::BridgeFederationRelay)
    );
    assert_eq!(Surface::for_point(EnforcementPoint::CapabilityGrant), None);
}

#[test]
fn assurance_conversions_roundtrip_between_boundary_and_residency() {
    for (res, bnd) in [
        (
            ResidencyAssurance::SelfDeclared,
            BoundaryAssurance::SelfDeclared,
        ),
        (
            ResidencyAssurance::OrgAttested,
            BoundaryAssurance::OrgAttested,
        ),
        (
            ResidencyAssurance::ProviderVerified,
            BoundaryAssurance::ProviderVerified,
        ),
    ] {
        assert_eq!(assurance_to_boundary(res), bnd);
        assert_eq!(assurance_to_residency(bnd), res);
    }
}

#[test]
fn peer_asserted_claim_caps_untrusted_peers_to_self_declared() {
    let mut trust_roots = BTreeSet::new();
    trust_roots.insert(String::from("trusted-peer-a"));

    assert!(is_trusted_peer("trusted-peer-a", &trust_roots));
    assert!(!is_trusted_peer("untrusted-peer-b", &trust_roots));

    let untrusted = peer_asserted_claim(
        "untrusted-peer-b",
        &trust_roots,
        sample_claim(ResidencyAssurance::ProviderVerified),
    );
    assert_eq!(untrusted.assurance, ResidencyAssurance::SelfDeclared);

    let trusted = peer_asserted_claim(
        "trusted-peer-a",
        &trust_roots,
        sample_claim(ResidencyAssurance::ProviderVerified),
    );
    assert_eq!(trusted.assurance, ResidencyAssurance::ProviderVerified);

    assert!(FrameworkOutcome::Allow.is_allow());
    assert_eq!(FrameworkOutcome::Allow.name(), "allow");
}

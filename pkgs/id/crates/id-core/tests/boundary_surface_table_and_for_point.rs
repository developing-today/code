#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::boundary::EnforcementPoint;
use id_core::boundary_surfaces::Surface;
use id_core::residency::Plane;

#[test]
fn surface_scope_table_names_points_planes_and_serde_match_design() {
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

    for surface in [
        Surface::SignupLogin,
        Surface::WorldMembershipBlobs,
        Surface::BridgeFederationRelay,
    ] {
        for &pt in surface.enforcement_points() {
            assert_eq!(Surface::for_point(pt), Some(surface));
        }
        let json = serde_json::to_string(&surface).unwrap();
        assert_eq!(json, format!("\"{}\"", surface.name()));
        assert_eq!(serde_json::from_str::<Surface>(&json).unwrap(), surface);
    }

    assert_eq!(Surface::for_point(EnforcementPoint::CapabilityGrant), None);
}

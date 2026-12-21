#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_core::boundary::AssuranceLevel as BoundaryAssurance;
use id_core::boundary_surfaces::{
    FrameworkOutcome, Surface, assurance_to_boundary, assurance_to_residency, is_trusted_peer,
};
use id_core::residency::AssuranceLevel as ResidencyAssurance;

#[test]
fn surface_enforcement_points_round_trip_via_for_point() {
    for surface in [
        Surface::SignupLogin,
        Surface::WorldMembershipBlobs,
        Surface::BridgeFederationRelay,
    ] {
        assert!(!surface.name().is_empty());
        assert!(!surface.hop_planes().is_empty());
        assert!(!surface.enforcement_points().is_empty());
        for &pt in surface.enforcement_points() {
            assert_eq!(Surface::for_point(pt), Some(surface));
        }
    }
}

#[test]
fn assurance_conversions_are_bijective() {
    let pairs = [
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
    ];
    for (res, bnd) in pairs {
        assert_eq!(assurance_to_boundary(res), bnd);
        assert_eq!(assurance_to_residency(bnd), res);
    }
}

#[test]
fn framework_outcome_and_trusted_peer_helpers_behave_consistently() {
    assert!(FrameworkOutcome::Allow.is_allow());
    assert_eq!(FrameworkOutcome::Allow.name(), "allow");

    let denied = FrameworkOutcome::Deny {
        placement: vec![],
        assurance: vec![],
    };
    assert!(!denied.is_allow());
    assert_eq!(denied.name(), "deny");

    let roots: BTreeSet<String> = ["peer-alpha".to_owned(), "peer-beta".to_owned()]
        .into_iter()
        .collect();
    assert!(is_trusted_peer("peer-alpha", &roots));
    assert!(!is_trusted_peer("peer-gamma", &roots));
}

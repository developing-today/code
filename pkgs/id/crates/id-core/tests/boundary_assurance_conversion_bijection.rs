#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::boundary::AssuranceLevel as BoundaryAssurance;
use id_core::boundary_surfaces::{assurance_to_boundary, assurance_to_residency};
use id_core::residency::AssuranceLevel as ResidencyAssurance;

#[test]
fn assurance_conversions_are_exact_inverses() {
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
        assert_eq!(assurance_to_residency(assurance_to_boundary(res)), res);
        assert_eq!(assurance_to_boundary(assurance_to_residency(bnd)), bnd);
    }
}

//! Spec-derived test table for `id_core::boundary_surfaces` (Refs #20793, #20785).
//!
//! Covers:
//! - `Surface` mapping table (`name`, `enforcement_points`, `hop_planes`,
//!   `for_point` including `CapabilityGrant -> None`).
//! - `FrameworkOutcome` `is_allow` and `name` table across all 5 variants.
//! - Bidirectional `assurance_to_boundary` / `assurance_to_residency` roundtrip.
//! - `is_trusted_peer` membership check.
//! - `DecisionLogEntry` and `EvidenceClass` strict `serde` roundtrip and
//!   unknown-field rejection.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::boundary::{ActorId, AssuranceLevel as BoundaryAssurance, EnforcementPoint, ScopeRef};
use id_core::boundary_surfaces::{
    DecisionLogEntry, EvidenceClass, FrameworkOutcome, Surface, assurance_to_boundary,
    assurance_to_residency, is_trusted_peer,
};
use id_core::residency::{AssuranceLevel as ResidencyAssurance, Plane};

#[test]
fn surface_scope_and_enforcement_point_table() {
    let cases: &[(Surface, &str, &[EnforcementPoint], &[Plane])] = &[
        (
            Surface::SignupLogin,
            "signup_login",
            &[EnforcementPoint::AccountCreation, EnforcementPoint::Login],
            &[Plane::Transport, Plane::Storage],
        ),
        (
            Surface::WorldMembershipBlobs,
            "world_membership_blobs",
            &[
                EnforcementPoint::WorldMembership,
                EnforcementPoint::BlobStorage,
            ],
            &[Plane::Storage, Plane::Processing],
        ),
        (
            Surface::BridgeFederationRelay,
            "bridge_federation_relay",
            &[
                EnforcementPoint::BridgeFederation,
                EnforcementPoint::RelayTransit,
            ],
            &[Plane::Transport],
        ),
    ];

    for &(surface, expected_name, expected_points, expected_planes) in cases {
        assert_eq!(surface.name(), expected_name);
        assert_eq!(surface.enforcement_points(), expected_points);
        assert_eq!(surface.hop_planes(), expected_planes);
        for &pt in expected_points {
            assert_eq!(Surface::for_point(pt), Some(surface));
        }
    }

    assert_eq!(Surface::for_point(EnforcementPoint::CapabilityGrant), None);
}

#[test]
fn framework_outcome_is_allow_and_name_table() {
    let cases: &[(FrameworkOutcome, bool, &str)] = &[
        (FrameworkOutcome::Allow, true, "allow"),
        (
            FrameworkOutcome::Warn {
                placement: Vec::new(),
                assurance: Vec::new(),
            },
            true,
            "warn",
        ),
        (
            FrameworkOutcome::StepUp {
                placement: Vec::new(),
                assurance: Vec::new(),
            },
            false,
            "step_up",
        ),
        (
            FrameworkOutcome::Quarantine {
                placement: Vec::new(),
                assurance: Vec::new(),
            },
            false,
            "quarantine",
        ),
        (
            FrameworkOutcome::Deny {
                placement: Vec::new(),
                assurance: Vec::new(),
            },
            false,
            "deny",
        ),
    ];

    for (outcome, expected_allow, expected_name) in cases {
        assert_eq!(outcome.is_allow(), *expected_allow);
        assert_eq!(outcome.name(), *expected_name);
    }
}

#[test]
fn assurance_level_conversion_roundtrip_and_trusted_peer_table() {
    let levels = [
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
    for (res, bnd) in levels {
        assert_eq!(assurance_to_boundary(res), bnd);
        assert_eq!(assurance_to_residency(bnd), res);
    }

    let mut roots = BTreeSet::new();
    roots.insert("peer-alpha.example".to_owned());
    roots.insert("peer-beta.example".to_owned());

    assert!(is_trusted_peer("peer-alpha.example", &roots));
    assert!(is_trusted_peer("peer-beta.example", &roots));
    assert!(!is_trusted_peer("peer-gamma.example", &roots));
    assert!(!is_trusted_peer("", &roots));
}

#[test]
fn decision_log_entry_serde_roundtrip_and_deny_unknown_fields() {
    let entry = DecisionLogEntry {
        surface: Surface::SignupLogin.name().to_owned(),
        scope: ScopeRef::World("world-01".to_owned()),
        boundary_version: 3,
        evidence_classes: vec![EvidenceClass {
            plane: "transport".to_owned(),
            source: "provider_control_plane".to_owned(),
            assurance: BoundaryAssurance::ProviderVerified,
        }],
        minimum_assurance: Some(BoundaryAssurance::OrgAttested),
        outcome: "deny".to_owned(),
        reasons: vec!["missing_evidence".to_owned()],
        actor: ActorId("operator-1".to_owned()),
        at: 1_735_344_000,
    };

    let Ok(json) = serde_json::to_string(&entry) else {
        panic!("DecisionLogEntry must serialize");
    };
    let Ok(decoded) = serde_json::from_str::<DecisionLogEntry>(&json) else {
        panic!("DecisionLogEntry must deserialize");
    };
    assert_eq!(decoded, entry);

    // deny_unknown_fields on EvidenceClass must reject extra raw fields.
    let bad_evidence =
        r#"{"plane":"transport","source":"peer","assurance":"self_declared","raw_ip":"1.2.3.4"}"#;
    assert!(serde_json::from_str::<EvidenceClass>(bad_evidence).is_err());
}

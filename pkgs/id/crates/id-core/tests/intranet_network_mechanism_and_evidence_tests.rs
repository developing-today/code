#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::boundary::AssuranceLevel;
use id_core::intranet::{IdpAssertionEvidence, NetworkEvidence, NetworkMechanism};

#[test]
fn mechanism_names_strength_order_and_is_ip() {
    assert_eq!(NetworkMechanism::SourceIp.name(), "source_ip");
    assert_eq!(
        NetworkMechanism::OverlayMembership.name(),
        "overlay_membership"
    );
    assert_eq!(NetworkMechanism::MtlsIdentity.name(), "mtls_identity");
    assert_eq!(NetworkMechanism::IdpAssertion.name(), "idp_assertion");

    assert!(NetworkMechanism::SourceIp.is_ip());
    assert!(!NetworkMechanism::OverlayMembership.is_ip());
    assert!(!NetworkMechanism::MtlsIdentity.is_ip());
    assert!(!NetworkMechanism::IdpAssertion.is_ip());

    assert!(NetworkMechanism::SourceIp < NetworkMechanism::OverlayMembership);
    assert!(NetworkMechanism::OverlayMembership < NetworkMechanism::MtlsIdentity);
    assert!(NetworkMechanism::MtlsIdentity < NetworkMechanism::IdpAssertion);
}

#[test]
fn network_evidence_any_offered_and_ip_only_flags() {
    let empty = NetworkEvidence::default();
    assert!(!empty.any_offered());
    assert!(!empty.ip_only());

    let ip_only = NetworkEvidence {
        source_ip: Some("10.1.2.3".parse().unwrap()),
        ..Default::default()
    };
    assert!(ip_only.any_offered());
    assert!(ip_only.ip_only());

    let ip_plus_idp = NetworkEvidence {
        source_ip: Some("10.1.2.3".parse().unwrap()),
        idp_assertion: Some(IdpAssertionEvidence {
            issuer: "idp.example".to_string(),
            assurance: AssuranceLevel::OrgAttested,
        }),
        ..Default::default()
    };
    assert!(ip_plus_idp.any_offered());
    assert!(!ip_plus_idp.ip_only());
}

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_cli::boundary_evidence::{
    AppEvidenceVerifier, ClaimsBuilder, EVIDENCE_DOMAIN, PeerWindow, issuer_key, plane_from_name,
    plane_name,
};
use id_core::residency::Plane;

#[test]
fn plane_name_and_from_name_roundtrip() {
    assert_eq!(EVIDENCE_DOMAIN, b"id.boundary.evidence.v1\0");
    assert_eq!(plane_name(Plane::Storage), "storage");
    assert_eq!(plane_name(Plane::Processing), "processing");
    assert_eq!(plane_from_name("storage"), Some(Plane::Storage));
    assert_eq!(plane_from_name("processing"), Some(Plane::Processing));
    assert_eq!(plane_from_name("nonexistent-plane"), None);
    assert!(issuer_key("not-hex").is_none());
}

#[test]
fn peer_window_holds_respects_inclusive_bounds_and_verifier_debug() {
    let unbounded = PeerWindow::default();
    assert!(unbounded.holds(0));
    assert!(unbounded.holds(u64::MAX));

    let bounded = PeerWindow {
        valid_from: Some(100),
        expires_at: Some(200),
    };
    assert!(!bounded.holds(99));
    assert!(bounded.holds(100));
    assert!(bounded.holds(150));
    assert!(!bounded.holds(201));

    let verifier = AppEvidenceVerifier::new(|| 150);
    verifier.register_local("local-issuer");
    verifier.revoke_issuer("local-issuer");
    assert!(!format!("{verifier:?}").is_empty());

    let roots = BTreeSet::new();
    let claims = ClaimsBuilder::new(&roots, "subj-1").build();
    assert!(claims.is_empty());
}

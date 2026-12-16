#![allow(clippy::unwrap_used, clippy::expect_used)]

use fleet_cert::algorithm::AlgorithmId;
use fleet_cert::model::{
    BundleType, IssuerPurpose, MANIFEST_SCHEMA, REVOCATION_REASONS, REVOCATION_SCHEMA,
    RevokeTarget, resolve_slots,
};

#[test]
fn model_constants_enums_and_slot_resolution() {
    assert_eq!(MANIFEST_SCHEMA, "fleet-cert-manifest/v1");
    assert_eq!(REVOCATION_SCHEMA, "fleet-cert-revocation/v1");
    assert!(!REVOCATION_REASONS.is_empty());

    for p in [IssuerPurpose::General, IssuerPurpose::WebServer] {
        assert_eq!(IssuerPurpose::parse(p.as_str()).unwrap(), p);
    }
    assert!(IssuerPurpose::parse("invalid-purpose").is_err());

    for bt in [
        BundleType::RootSet,
        BundleType::IssuerSet,
        BundleType::Leaf,
        BundleType::Trust,
    ] {
        assert!(!bt.as_str().is_empty());
    }

    for rt in [RevokeTarget::Leaf, RevokeTarget::Issuer, RevokeTarget::Root] {
        assert_eq!(RevokeTarget::parse(rt.as_str()).unwrap(), rt);
    }
    assert!(RevokeTarget::parse("bogus").is_err());

    let slots = resolve_slots(&[AlgorithmId::Ed25519, AlgorithmId::P256], None).unwrap();
    assert_eq!(slots.len(), 2);
}

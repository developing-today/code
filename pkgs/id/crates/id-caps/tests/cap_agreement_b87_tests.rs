#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_caps::cap_agreement::{
    AgreementVerificationError, SESSION_AGREEMENT_SCHEMA_VERSION, SessionCapabilityAgreement,
};

fn build_valid_agreement(world_id: &str) -> SessionCapabilityAgreement {
    let mut agreement = SessionCapabilityAgreement {
        schema_version: SESSION_AGREEMENT_SCHEMA_VERSION,
        world_id: world_id.to_string(),
        release_digest: "sha256:release-b87".to_string(),
        client_platform: "linux-x86_64".to_string(),
        granted: BTreeMap::new(),
        optional_status: Vec::new(),
        active_specializations: vec!["spec-a".to_string(), "spec-b".to_string()],
        server_bundle_hash: None,
        agreed_at_seq: 42,
        outcome_digest: [9u8; 32],
        agreement_hash: [0u8; 32],
    };
    agreement.agreement_hash = agreement.compute_hash();
    agreement
}

#[test]
fn valid_agreement_passes_integrity_and_peer_match() {
    let a = build_valid_agreement("world-b87");
    let b = a.clone();

    assert!(a.verify_integrity().is_ok());
    assert!(a.matches_peer(&b).is_ok());
    assert_eq!(a.agreement_hash_hex().len(), 64);
    assert!(a.absent_optionals().is_empty());
    assert!(a.granted_optionals().is_empty());
}

#[test]
fn tampered_agreement_fails_digest_and_schema_checks() {
    let mut bad_hash = build_valid_agreement("world-b87");
    bad_hash.agreement_hash[0] ^= 0xff;
    assert!(matches!(
        bad_hash.verify_integrity(),
        Err(AgreementVerificationError::DigestMismatch { .. })
    ));

    let mut bad_schema = build_valid_agreement("world-b87");
    bad_schema.schema_version = SESSION_AGREEMENT_SCHEMA_VERSION + 99;
    assert!(matches!(
        bad_schema.verify_integrity(),
        Err(AgreementVerificationError::UnsupportedSchemaVersion { .. })
    ));
}

#[test]
fn uncanonical_specializations_and_peer_mismatch_are_rejected() {
    let mut unsorted = build_valid_agreement("world-b87");
    unsorted.active_specializations = vec!["z-spec".to_string(), "a-spec".to_string()];
    unsorted.agreement_hash = unsorted.compute_hash();
    assert_eq!(
        unsorted.verify_integrity(),
        Err(AgreementVerificationError::UncanonicalSpecializations)
    );

    let a = build_valid_agreement("world-alpha");
    let b = build_valid_agreement("world-beta");
    assert!(matches!(
        a.matches_peer(&b),
        Err(AgreementVerificationError::PeerMismatch { .. })
    ));
}

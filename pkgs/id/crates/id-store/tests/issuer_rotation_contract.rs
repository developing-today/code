#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_store::issuer_rotation::{
    ISSUER_ROTATION_KIND, IssuerRotation, RotationError, RotationMode, SUCCESSOR_PROOF_DOMAIN,
    check_rotation, is_rotation_kind, recovery_commitment, references_rotation,
};
use p2panda_core::Hash;

#[test]
fn rotation_constants_and_helpers_match_contract() {
    assert_eq!(ISSUER_ROTATION_KIND, "issuer.rotation");
    assert_eq!(SUCCESSOR_PROOF_DOMAIN, "issuer-rotation-v1 successor proof");
    assert!(is_rotation_kind(ISSUER_ROTATION_KIND));
    assert!(!is_rotation_kind("issuer.other"));

    let recovery_key = [9u8; 32];
    assert_eq!(
        recovery_commitment(&recovery_key),
        Hash::digest(&recovery_key)
    );

    let target = Hash::digest(b"rot-1");
    let other = Hash::digest(b"rot-2");
    assert!(references_rotation(&[other, target], &target));
    assert!(!references_rotation(&[other], &target));
}

#[test]
fn check_rotation_rejects_wrong_kind_and_routine_compromise_assertion() {
    let mut rot = IssuerRotation::unsigned(
        RotationMode::Routine,
        [1u8; 32],
        Hash::digest(b"currency"),
        0,
        None,
        [2u8; 32],
        Some(Hash::digest(b"compromise")),
    );

    assert!(matches!(
        check_rotation("wrong.kind", &rot),
        Err(RotationError::KindMismatch { .. })
    ));
    assert_eq!(
        check_rotation(ISSUER_ROTATION_KIND, &rot),
        Err(RotationError::AssertedCompromiseOnRoutine)
    );

    rot.asserted_compromise_from = None;
    assert_eq!(
        check_rotation(ISSUER_ROTATION_KIND, &rot),
        Err(RotationError::SuccessorProofInvalid)
    );
}

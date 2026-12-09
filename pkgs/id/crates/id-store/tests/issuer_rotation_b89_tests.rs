#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_store::issuer_rotation::{
    ISSUER_ROTATION_KIND, IssuerRotation, RotationError, RotationMode, check_rotation,
    is_rotation_kind, issuer_id, recovery_commitment, references_rotation,
};
use p2panda_core::Hash;

#[test]
fn routine_rotation_proves_and_validates_successor() {
    assert!(is_rotation_kind(ISSUER_ROTATION_KIND));
    let current = SigningKey::from_bytes(&[111; 32]);
    let successor = SigningKey::from_bytes(&[112; 32]);
    let issuer = issuer_id(&current);
    let succ_id = issuer_id(&successor);
    let currency = Hash::new(b"currency-1");

    let mut rot = IssuerRotation::unsigned(
        RotationMode::Routine,
        issuer,
        currency,
        0,
        None,
        succ_id,
        None,
    );
    assert!(!rot.verify_successor_proof());
    rot.prove_successor(&successor).unwrap();
    assert!(rot.verify_successor_proof());
    rot.validate(&issuer, None).unwrap();
    check_rotation(ISSUER_ROTATION_KIND, &rot).unwrap();
}

#[test]
fn routine_rotation_rejects_self_successor_and_wrong_kind() {
    let current = SigningKey::from_bytes(&[113; 32]);
    let issuer = issuer_id(&current);
    let currency = Hash::new(b"currency-2");

    let mut rot = IssuerRotation::unsigned(
        RotationMode::Routine,
        issuer,
        currency,
        0,
        None,
        issuer,
        None,
    );
    rot.prove_successor(&current).unwrap();
    assert_eq!(
        rot.validate(&issuer, None),
        Err(RotationError::RoutineSuccessorIsAuthor)
    );
    assert!(matches!(
        check_rotation("wrong.kind", &rot),
        Err(RotationError::KindMismatch { .. })
    ));
}

#[test]
fn compromise_recovery_requires_matching_commitment_and_references_helper() {
    let origin = SigningKey::from_bytes(&[114; 32]);
    let recovery = SigningKey::from_bytes(&[115; 32]);
    let successor = SigningKey::from_bytes(&[116; 32]);
    let issuer = issuer_id(&origin);
    let rec_id = issuer_id(&recovery);
    let commit = recovery_commitment(&rec_id);
    let currency = Hash::new(b"currency-3");

    let mut rot = IssuerRotation::unsigned(
        RotationMode::CompromiseRecovery,
        issuer,
        currency,
        0,
        None,
        issuer_id(&successor),
        None,
    );
    rot.prove_successor(&successor).unwrap();

    assert_eq!(
        rot.validate(&rec_id, None),
        Err(RotationError::RecoveryCommitmentMissing)
    );
    assert_eq!(
        rot.validate(&issuer, Some(&commit)),
        Err(RotationError::RecoveryAuthorMismatch)
    );
    rot.validate(&rec_id, Some(&commit)).unwrap();

    let ev = Hash::new(b"rot-ev");
    assert!(references_rotation(&[ev], &ev));
    assert!(!references_rotation(&[], &ev));
}

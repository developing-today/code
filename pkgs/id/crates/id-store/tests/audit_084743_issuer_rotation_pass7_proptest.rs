//! Pass 7 property-based integration tests for `id_store::issuer_rotation`
//! (`check_rotation`, `IssuerRotation::validate`, `prove_successor`,
//! `verify_successor_proof`, `recovery_commitment`, and strict JSON round-trips).

use id_store::issuer_rotation::{
    ISSUER_ROTATION_KIND, IssuerRotation, RotationError, RotationMode, check_rotation,
    is_rotation_kind, issuer_id, recovery_commitment,
};
use p2panda_core::{Hash, SigningKey};
use proptest::prelude::*;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `is_rotation_kind` matches only `ISSUER_ROTATION_KIND`, and `check_rotation`
    /// enforces kind, consecutive generation bounds, predecessor rules, and
    /// routine-mode compromise prohibition.
    #[test]
    fn prop_check_rotation_kind_and_shape_bounds(
        bad_kind in "[a-z.]{1,20}",
        author_seed in 1u8..=100u8,
        succ_seed in 101u8..=200u8,
        currency_bytes in any::<[u8; 32]>(),
        prev_bytes in any::<[u8; 32]>(),
        nonzero_from in 1u64..=10_000u64,
    ) {
        prop_assume!(bad_kind != ISSUER_ROTATION_KIND);
        prop_assert!(is_rotation_kind(ISSUER_ROTATION_KIND));
        prop_assert!(!is_rotation_kind(&bad_kind));

        let author_key = signing_key(author_seed);
        let succ_key = signing_key(succ_seed);
        let id = issuer_id(&author_key);
        let succ_id = issuer_id(&succ_key);
        let currency_id = Hash::from_bytes(currency_bytes);
        let prev_hash = Hash::from_bytes(prev_bytes);

        let mut valid_gen0 = IssuerRotation::unsigned(
            RotationMode::Routine,
            id,
            currency_id,
            0,
            None,
            succ_id,
            None,
        );
        valid_gen0
            .prove_successor(&succ_key)
            .map_err(|e| TestCaseError::fail(format!("prove_successor: {e}")))?;

        prop_assert_eq!(
            check_rotation(&bad_kind, &valid_gen0),
            Err(RotationError::KindMismatch { kind: bad_kind })
        );
        prop_assert_eq!(check_rotation(ISSUER_ROTATION_KIND, &valid_gen0), Ok(()));

        // u64::MAX saturates to_generation == u64::MAX -> NonConsecutiveGeneration.
        let max_rot = IssuerRotation::unsigned(
            RotationMode::Routine,
            id,
            currency_id,
            u64::MAX,
            Some(prev_hash),
            succ_id,
            None,
        );
        prop_assert_eq!(
            check_rotation(ISSUER_ROTATION_KIND, &max_rot),
            Err(RotationError::NonConsecutiveGeneration)
        );

        // Generation 0 with a predecessor -> UnexpectedPredecessor.
        let unexpected_pred = IssuerRotation::unsigned(
            RotationMode::Routine,
            id,
            currency_id,
            0,
            Some(prev_hash),
            succ_id,
            None,
        );
        prop_assert_eq!(
            check_rotation(ISSUER_ROTATION_KIND, &unexpected_pred),
            Err(RotationError::UnexpectedPredecessor)
        );

        // Non-zero generation without a predecessor -> MissingPredecessor.
        let missing_pred = IssuerRotation::unsigned(
            RotationMode::Routine,
            id,
            currency_id,
            nonzero_from,
            None,
            succ_id,
            None,
        );
        prop_assert_eq!(
            check_rotation(ISSUER_ROTATION_KIND, &missing_pred),
            Err(RotationError::MissingPredecessor)
        );

        // Routine rotation with asserted_compromise_from -> AssertedCompromiseOnRoutine.
        let routine_compromise = IssuerRotation::unsigned(
            RotationMode::Routine,
            id,
            currency_id,
            0,
            None,
            succ_id,
            Some(prev_hash),
        );
        prop_assert_eq!(
            check_rotation(ISSUER_ROTATION_KIND, &routine_compromise),
            Err(RotationError::AssertedCompromiseOnRoutine)
        );
    }

    /// Valid successor proofs verify strictly, and flipping any byte of the
    /// proof or using the wrong signing key fails verification.
    #[test]
    fn prop_successor_proof_verifies_strictly_and_detects_tamper(
        author_seed in 1u8..=80u8,
        succ_seed in 81u8..=160u8,
        wrong_seed in 161u8..=240u8,
        flip_idx in 0usize..64usize,
        currency_bytes in any::<[u8; 32]>(),
    ) {
        let author_key = signing_key(author_seed);
        let succ_key = signing_key(succ_seed);
        let wrong_key = signing_key(wrong_seed);
        let id = issuer_id(&author_key);
        let succ_id = issuer_id(&succ_key);
        let currency_id = Hash::from_bytes(currency_bytes);

        let mut rot = IssuerRotation::unsigned(
            RotationMode::Routine,
            id,
            currency_id,
            0,
            None,
            succ_id,
            None,
        );
        prop_assert!(!rot.verify_successor_proof());

        rot.prove_successor(&wrong_key)
            .map_err(|e| TestCaseError::fail(format!("prove wrong: {e}")))?;
        prop_assert!(!rot.verify_successor_proof());
        prop_assert_eq!(
            check_rotation(ISSUER_ROTATION_KIND, &rot),
            Err(RotationError::SuccessorProofInvalid)
        );

        rot.prove_successor(&succ_key)
            .map_err(|e| TestCaseError::fail(format!("prove succ: {e}")))?;
        prop_assert!(rot.verify_successor_proof());
        prop_assert_eq!(rot.validate(&id, None), Ok(()));

        rot.successor_proof[flip_idx] ^= 0x01;
        prop_assert!(!rot.verify_successor_proof());
        prop_assert_eq!(
            rot.validate(&id, None),
            Err(RotationError::SuccessorProofInvalid)
        );
    }

    /// `validate` refuses routine self-rotation (`RoutineSuccessorIsAuthor`) and
    /// enforces `RecoveryCommitmentMissing` / `RecoveryAuthorMismatch` in
    /// `CompromiseRecovery` mode.
    #[test]
    fn prop_validate_routine_self_rotation_and_recovery_commitment_rules(
        author_seed in 1u8..=80u8,
        recovery_seed in 81u8..=160u8,
        succ_seed in 161u8..=240u8,
        currency_bytes in any::<[u8; 32]>(),
    ) {
        let author_key = signing_key(author_seed);
        let recovery_key = signing_key(recovery_seed);
        let succ_key = signing_key(succ_seed);

        let author_id = issuer_id(&author_key);
        let recovery_id = issuer_id(&recovery_key);
        let succ_id = issuer_id(&succ_key);
        let currency_id = Hash::from_bytes(currency_bytes);

        let mut self_rot = IssuerRotation::unsigned(
            RotationMode::Routine,
            author_id,
            currency_id,
            0,
            None,
            author_id,
            None,
        );
        self_rot
            .prove_successor(&author_key)
            .map_err(|e| TestCaseError::fail(format!("prove self: {e}")))?;
        prop_assert_eq!(
            self_rot.validate(&author_id, None),
            Err(RotationError::RoutineSuccessorIsAuthor)
        );

        let mut rec_rot = IssuerRotation::unsigned(
            RotationMode::CompromiseRecovery,
            author_id,
            currency_id,
            0,
            None,
            succ_id,
            None,
        );
        rec_rot
            .prove_successor(&succ_key)
            .map_err(|e| TestCaseError::fail(format!("prove recovery succ: {e}")))?;

        let commit = recovery_commitment(&recovery_id);
        prop_assert_eq!(
            rec_rot.validate(&recovery_id, None),
            Err(RotationError::RecoveryCommitmentMissing)
        );
        prop_assert_eq!(
            rec_rot.validate(&author_id, Some(&commit)),
            Err(RotationError::RecoveryAuthorMismatch)
        );
        prop_assert_eq!(rec_rot.validate(&recovery_id, Some(&commit)), Ok(()));

        // JSON round-trip preserves signature validity and rejects unknown fields.
        let encoded = serde_json::to_string(&rec_rot)
            .map_err(|e| TestCaseError::fail(format!("to_string: {e}")))?;
        let decoded: IssuerRotation = serde_json::from_str(&encoded)
            .map_err(|e| TestCaseError::fail(format!("from_str: {e}")))?;
        prop_assert_eq!(decoded.clone(), rec_rot);
        prop_assert!(decoded.verify_successor_proof());

        let mut val: serde_json::Value = serde_json::from_str(&encoded)
            .map_err(|e| TestCaseError::fail(format!("parse value: {e}")))?;
        if let Some(obj) = val.as_object_mut() {
            obj.insert("extra_unknown".to_owned(), serde_json::json!(1));
        }
        let tampered = serde_json::to_string(&val)
            .map_err(|e| TestCaseError::fail(format!("serialize tampered: {e}")))?;
        prop_assert!(serde_json::from_str::<IssuerRotation>(&tampered).is_err());
    }
}

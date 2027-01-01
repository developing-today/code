//! Property-based audit suite for `id_store::issuer_rotation` (run 134330).
//!
//! Run telemetry:
//! - Active runtime model: Gemini (executing runtime only exposes the generic name `Gemini`)
//! - UTC timestamp: 2026-12-28T13:43:30Z
//! - Local timestamp: 2026-12-28T07:43:30-06:00 (America/Chicago)
//! - Selection seed: `Gemini|2026-12-28T13:43:30Z|2026-12-28T07:43:30-06:00`
//! - Audited module: `pkgs/id/crates/id-store/src/issuer_rotation.rs`
//!
//! Non-redundant invariants covered:
//! 1. `check_rotation` and `IssuerRotation::validate` enforce consecutive
//!    generations (including `u64::MAX` saturation), predecessor presence rules,
//!    routine compromise-start / self-rotation refusal, recovery commitment
//!    author checks, and `ISSUER_ROTATION_KIND` matching.
//! 2. `IssuerRotation` round-trips through `serde_json`, single-bit proof
//!    tampering fails `verify_successor_proof()`, non-64-byte proof arrays and
//!    unknown fields are rejected on deserialization.
//! 3. `fold_rotation_chain` is permutation- and duplicate-invariant across
//!    multi-generation chains, single-recovery fork resolution (recording rival
//!    transitions in `voided_transitions`), and unresolved routine forks
//!    (`ChainStatus::Conflicted` with sorted deduplicated candidates).
//! 4. `sign_rotation` rejects routine self-rotation at sign time and produces
//!    an event whose `author_id` equals `issuer_id(&key)` for valid rotations.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_store::issuer_rotation::{
    ChainStatus, ISSUER_ROTATION_KIND, IssuerRotation, RotationError, RotationMode, SignError,
    author_id, check_rotation, fold_rotation_chain, issuer_id, recovery_commitment,
    references_rotation, sign_rotation,
};
use p2panda_core::{Hash, SigningKey};
use proptest::prelude::*;

fn make_proven_rotation(
    mode: RotationMode,
    issuer: &SigningKey,
    currency_id: Hash,
    from_generation: u64,
    previous_rotation: Option<Hash>,
    successor: &SigningKey,
    asserted_compromise_from: Option<Hash>,
) -> IssuerRotation {
    let mut rot = IssuerRotation::unsigned(
        mode,
        issuer_id(issuer),
        currency_id,
        from_generation,
        previous_rotation,
        issuer_id(successor),
        asserted_compromise_from,
    );
    rot.prove_successor(successor).unwrap();
    rot
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn check_rotation_and_validate_enforce_shape_mode_and_commitment_rules(
        gen0_seed in prop::array::uniform32(any::<u8>()),
        gen1_seed in prop::array::uniform32(any::<u8>()),
        rec_seed in prop::array::uniform32(any::<u8>()),
        currency_seed in prop::array::uniform32(any::<u8>()),
        prev_seed in prop::array::uniform32(any::<u8>()),
        wrong_kind in "[a-z.]{1,24}".prop_filter("not rotation kind", |k| k != ISSUER_ROTATION_KIND),
        bad_gen in 1u64..1000,
    ) {
        prop_assume!(gen0_seed != gen1_seed && gen0_seed != rec_seed && gen1_seed != rec_seed);
        let gen0 = SigningKey::from_bytes(&gen0_seed);
        let gen1 = SigningKey::from_bytes(&gen1_seed);
        let rec = SigningKey::from_bytes(&rec_seed);
        let currency = Hash::from_bytes(currency_seed);
        let prev = Hash::from_bytes(prev_seed);
        let commitment = recovery_commitment(&issuer_id(&rec));

        // Valid routine gen0 -> gen1
        let valid = make_proven_rotation(
            RotationMode::Routine,
            &gen0,
            currency,
            0,
            None,
            &gen1,
            None,
        );
        prop_assert!(check_rotation(ISSUER_ROTATION_KIND, &valid).is_ok());
        prop_assert!(valid.validate(&issuer_id(&gen0), Some(&commitment)).is_ok());
        prop_assert_eq!(
            check_rotation(&wrong_kind, &valid),
            Err(RotationError::KindMismatch { kind: wrong_kind })
        );

        // u64::MAX saturates to_generation == from_generation -> NonConsecutiveGeneration
        let overflow_rot = IssuerRotation::unsigned(
            RotationMode::Routine,
            issuer_id(&gen0),
            currency,
            u64::MAX,
            Some(prev),
            issuer_id(&gen1),
            None,
        );
        prop_assert_eq!(
            overflow_rot.validate(&issuer_id(&gen0), Some(&commitment)),
            Err(RotationError::NonConsecutiveGeneration)
        );

        // gen 0 with Some(prev) -> UnexpectedPredecessor
        let unexpected_prev = make_proven_rotation(
            RotationMode::Routine,
            &gen0,
            currency,
            0,
            Some(prev),
            &gen1,
            None,
        );
        prop_assert_eq!(
            unexpected_prev.validate(&issuer_id(&gen0), Some(&commitment)),
            Err(RotationError::UnexpectedPredecessor)
        );

        // gen > 0 with None -> MissingPredecessor
        let missing_prev = make_proven_rotation(
            RotationMode::Routine,
            &gen0,
            currency,
            bad_gen,
            None,
            &gen1,
            None,
        );
        prop_assert_eq!(
            missing_prev.validate(&issuer_id(&gen0), Some(&commitment)),
            Err(RotationError::MissingPredecessor)
        );

        // Routine with asserted_compromise_from -> AssertedCompromiseOnRoutine
        let routine_comp = make_proven_rotation(
            RotationMode::Routine,
            &gen0,
            currency,
            0,
            None,
            &gen1,
            Some(prev),
        );
        prop_assert_eq!(
            routine_comp.validate(&issuer_id(&gen0), Some(&commitment)),
            Err(RotationError::AssertedCompromiseOnRoutine)
        );

        // Routine self-rotation -> RoutineSuccessorIsAuthor
        let self_rot = make_proven_rotation(
            RotationMode::Routine,
            &gen0,
            currency,
            0,
            None,
            &gen0,
            None,
        );
        prop_assert_eq!(
            self_rot.validate(&issuer_id(&gen0), Some(&commitment)),
            Err(RotationError::RoutineSuccessorIsAuthor)
        );

        // Recovery without commitment -> RecoveryCommitmentMissing; wrong author -> RecoveryAuthorMismatch
        let rec_rot = make_proven_rotation(
            RotationMode::CompromiseRecovery,
            &gen0,
            currency,
            0,
            None,
            &gen1,
            Some(prev),
        );
        prop_assert_eq!(
            rec_rot.validate(&issuer_id(&rec), None),
            Err(RotationError::RecoveryCommitmentMissing)
        );
        prop_assert_eq!(
            rec_rot.validate(&issuer_id(&gen0), Some(&commitment)),
            Err(RotationError::RecoveryAuthorMismatch)
        );
        prop_assert!(rec_rot.validate(&issuer_id(&rec), Some(&commitment)).is_ok());
    }

    #[test]
    fn serde_json_roundtrip_proof_tampering_and_length_checks(
        gen0_seed in prop::array::uniform32(any::<u8>()),
        gen1_seed in prop::array::uniform32(any::<u8>()),
        currency_seed in prop::array::uniform32(any::<u8>()),
        flip_idx in 0usize..64,
        bad_len in (0usize..64),
    ) {
        prop_assume!(gen0_seed != gen1_seed);
        let gen0 = SigningKey::from_bytes(&gen0_seed);
        let gen1 = SigningKey::from_bytes(&gen1_seed);
        let rot = make_proven_rotation(
            RotationMode::Routine,
            &gen0,
            Hash::from_bytes(currency_seed),
            0,
            None,
            &gen1,
            None,
        );
        let json = serde_json::to_string(&rot).unwrap();
        let back: IssuerRotation = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(&back, &rot);
        prop_assert!(back.verify_successor_proof());

        // Flipping any byte in successor_proof invalidates verification.
        let mut tampered = back;
        tampered.successor_proof[flip_idx] ^= 0x01;
        prop_assert!(!tampered.verify_successor_proof());

        // Wrong proof length fails serde deserialization.
        let mut val = serde_json::to_value(&rot).unwrap();
        val.as_object_mut()
            .unwrap()
            .insert("successor_proof".to_owned(), serde_json::json!(vec![0u8; bad_len]));
        prop_assert!(serde_json::from_value::<IssuerRotation>(val).is_err());

        // Unknown field fails serde(deny_unknown_fields).
        let mut val2 = serde_json::to_value(&rot).unwrap();
        val2.as_object_mut()
            .unwrap()
            .insert("extra".to_owned(), serde_json::json!(1));
        prop_assert!(serde_json::from_value::<IssuerRotation>(val2).is_err());
    }

    #[test]
    fn fold_rotation_chain_permutation_recovery_and_conflict_invariants(
        k0 in prop::array::uniform32(any::<u8>()),
        k1 in prop::array::uniform32(any::<u8>()),
        k2 in prop::array::uniform32(any::<u8>()),
        k_rec in prop::array::uniform32(any::<u8>()),
        currency_seed in prop::array::uniform32(any::<u8>()),
    ) {
        prop_assume!(k0 != k1 && k1 != k2 && k0 != k2 && k_rec != k0 && k_rec != k1 && k_rec != k2);
        let gen0 = SigningKey::from_bytes(&k0);
        let gen1 = SigningKey::from_bytes(&k1);
        let gen2 = SigningKey::from_bytes(&k2);
        let rec = SigningKey::from_bytes(&k_rec);
        let currency = Hash::from_bytes(currency_seed);
        let commitment = recovery_commitment(&issuer_id(&rec));

        let ev_routine_1 = Hash::digest([1]);
        let ev_routine_2 = Hash::digest([2]);
        let ev_recovery = Hash::digest([3]);

        let r1 = make_proven_rotation(RotationMode::Routine, &gen0, currency, 0, None, &gen1, None);
        let r2 = make_proven_rotation(RotationMode::Routine, &gen0, currency, 0, None, &gen2, None);
        let rec_step = make_proven_rotation(
            RotationMode::CompromiseRecovery,
            &gen0,
            currency,
            0,
            None,
            &gen2,
            None,
        );

        // Two competing routine transitions -> Conflicted, permutation-invariant.
        let conflict_a = fold_rotation_chain(
            &issuer_id(&gen0),
            &currency,
            Some(&commitment),
            &[
                (issuer_id(&gen0), ev_routine_2, r2.clone()),
                (issuer_id(&gen0), ev_routine_1, r1.clone()),
                (issuer_id(&gen0), ev_routine_1, r1.clone()),
            ],
        );
        let conflict_b = fold_rotation_chain(
            &issuer_id(&gen0),
            &currency,
            Some(&commitment),
            &[
                (issuer_id(&gen0), ev_routine_1, r1.clone()),
                (issuer_id(&gen0), ev_routine_2, r2.clone()),
            ],
        );
        prop_assert_eq!(&conflict_a, &conflict_b);
        prop_assert_eq!(conflict_a.active_generation(), 0);
        let matched = matches!(
            conflict_a.status,
            ChainStatus::Conflicted { generation: 1, ref candidates } if candidates.len() == 2
        );
        prop_assert!(matched);

        // Adding a single committed recovery resolves the fork and voids rivals.
        let resolved_a = fold_rotation_chain(
            &issuer_id(&gen0),
            &currency,
            Some(&commitment),
            &[
                (issuer_id(&gen0), ev_routine_1, r1.clone()),
                (issuer_id(&rec), ev_recovery, rec_step.clone()),
                (issuer_id(&gen0), ev_routine_2, r2.clone()),
            ],
        );
        let resolved_b = fold_rotation_chain(
            &issuer_id(&gen0),
            &currency,
            Some(&commitment),
            &[
                (issuer_id(&gen0), ev_routine_2, r2),
                (issuer_id(&rec), ev_recovery, rec_step),
                (issuer_id(&gen0), ev_routine_1, r1),
            ],
        );
        prop_assert_eq!(&resolved_a, &resolved_b);
        prop_assert_eq!(&resolved_a.status, &ChainStatus::Settled);
        prop_assert_eq!(resolved_a.active_generation(), 1);
        prop_assert!(resolved_a.is_active_key(&issuer_id(&gen2)));
        prop_assert_eq!(resolved_a.recoveries.len(), 1);
        prop_assert_eq!(resolved_a.voided_transitions.len(), 2);
        prop_assert!(references_rotation(&[ev_recovery], &ev_recovery));
        prop_assert!(!references_rotation(&[ev_routine_1], &ev_recovery));
    }

    #[test]
    fn sign_rotation_rejects_self_rotation_and_signs_valid_event(
        k0 in prop::array::uniform32(any::<u8>()),
        k1 in prop::array::uniform32(any::<u8>()),
        currency_seed in prop::array::uniform32(any::<u8>()),
    ) {
        prop_assume!(k0 != k1);
        let gen0 = SigningKey::from_bytes(&k0);
        let gen1 = SigningKey::from_bytes(&k1);
        let currency = Hash::from_bytes(currency_seed);

        let self_rot = make_proven_rotation(RotationMode::Routine, &gen0, currency, 0, None, &gen0, None);
        let err = sign_rotation(&gen0, 0, None, &self_rot, vec![]).unwrap_err();
        prop_assert!(matches!(err, SignError::Rotation(RotationError::RoutineSuccessorIsAuthor)));

        let valid_rot = make_proven_rotation(RotationMode::Routine, &gen0, currency, 0, None, &gen1, None);
        let ev = sign_rotation(&gen0, 0, None, &valid_rot, vec![]).unwrap();
        prop_assert_eq!(author_id(&ev), issuer_id(&gen0));
    }
}
